//! Where apps come from. Adding a store (GitLab, Codeberg/Forgejo, F-Droid, Flathub,
//! winget, ...) means implementing [`Source`]; nothing else in the app changes.

pub mod addons;
pub mod appimagehub;
pub mod appstore;
pub mod apt_pin;
pub mod aur;
pub mod debget;
pub mod epic;
pub mod extensions;
pub mod fdroid;
pub mod flathub;
pub mod flatpaks;
pub mod fonts;
pub mod forgejo;
pub mod freetogame;
pub mod github;
pub mod gitlab;
pub mod gog;
pub mod homebrew;
pub mod hosts;
pub mod huggingface;
pub mod itch;
pub mod kept_list;
pub mod launchers;
pub mod linuxbrew;
pub mod live;
pub mod msstore;
pub mod obtainium;
pub mod openstore;
pub mod own;
pub mod play;
pub mod recipes;
pub mod repos;
pub mod scoop;
pub mod servers;
pub mod signed;
pub mod snap;
pub mod sparkle;
pub mod steam;
pub mod system;
pub mod theirs;
pub mod torrent;
pub mod web;
pub mod winget;
pub mod winget_index;
pub mod xcloud;

use crate::error::Result;
use crate::model::{AppSummary, Release, SourceKind};
use crate::platform::Platform;

/// A store's list of results read one by one, keeping each that can be read: one
/// item in a shape the store has changed costs that item, not the whole answer
/// (Steam once changed a field's type in a single game, and every search failed).
pub(crate) fn each<'de, D, T>(answer: D) -> std::result::Result<Vec<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::de::DeserializeOwned,
{
    use serde::Deserialize;
    let items = Vec::<serde_json::Value>::deserialize(answer)?;
    Ok(items.into_iter().filter_map(|item| serde_json::from_value(item).ok()).collect())
}

/// A field a store sends as `null` where it has nothing, read as nothing: the empty
/// list or text, not a failure of the whole answer. (Flathub does for an add-on,
/// which has no categories and no pictures, and the add-on's page would not load.)
pub(crate) fn or_nothing<'de, D, T>(answer: D) -> std::result::Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::de::DeserializeOwned + Default,
{
    use serde::Deserialize;
    Ok(Option::<T>::deserialize(answer)?.unwrap_or_default())
}

/// An app found on the device, as the source that looks after it knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnDevice {
    pub key: String,
    /// The name the app menu shows it under.
    pub name: String,
    /// False for one the source no longer lists, which came from somewhere else (on
    /// Arch, the AUR).
    pub offered: bool,
    /// The app-menu entry that says how it is started, where there is one.
    pub entry: Option<std::path::PathBuf>,
}

/// Several lists taken in turn, one from each until all are used up: a source's two
/// lists of one kind ("Multimedia" and "Local Media Player") read as one.
pub(crate) fn in_turn<T>(mut lists: Vec<std::vec::IntoIter<T>>) -> impl Iterator<Item = T> {
    let mut at = 0;
    std::iter::from_fn(move || {
        for _ in 0..lists.len() {
            let i = at % lists.len();
            at += 1;
            if let Some(item) = lists[i].next() {
                return Some(item);
            }
        }
        None
    })
}

/// How many of one source's lists are read at the same time.
pub(crate) const LISTS_AT_ONCE: usize = 6;

/// Read several lists of one source, a few at a time, and give them back in the order of
/// their names. One after another, F-Droid's (whose site can take ten seconds over one)
/// kept the person waiting for more than a minute.
pub(crate) fn read_lists(
    names: &[&str],
    read: impl Fn(&str) -> Vec<AppSummary> + Sync,
) -> Vec<std::vec::IntoIter<AppSummary>> {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let hand = || {
        let mut done = Vec::new();
        loop {
            let at = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let Some(name) = names.get(at) else { return done };
            done.push((at, read(name)));
        }
    };
    let mut lists: Vec<(usize, Vec<AppSummary>)> = std::thread::scope(|scope| {
        let hands: Vec<_> = (0..names.len().min(LISTS_AT_ONCE)).map(|_| scope.spawn(hand)).collect();
        hands.into_iter().flat_map(|hand| hand.join().unwrap_or_default()).collect()
    });
    lists.sort_by_key(|(at, _)| *at);
    lists.into_iter().map(|(_, apps)| apps.into_iter()).collect()
}

/// A helping of rows for the end of the home page (see [`Source::more`]): each a
/// title and its apps.
pub type Rows = Vec<(String, Vec<AppSummary>)>;

/// A source's apps of one kind, and what their order is.
#[derive(Debug, Clone)]
pub struct Browsed {
    /// "Popular on Flathub", "Top sellers on Steam": the order, and whose it is.
    pub order: String,
    pub apps: Vec<AppSummary>,
}

/// A source's lists of each kind of app as lists for the end of the home page (see
/// [`crate::shelves`]): those of `titles` it lists, one helping each, from
/// [`Source::browse`].
pub(crate) fn kind_shelves(source: &dyn Source, titles: &[(&'static str, &'static str)]) -> Vec<crate::shelves::Shelf> {
    titles
        .iter()
        .filter(|(key, _)| source.lists_kind(key))
        .map(|(key, title)| crate::shelves::Shelf { key, title, per: KIND_SHELF, first: 1 })
        .collect()
}

/// One of those, whole: [`Source::browse`] has no pages.
pub(crate) fn kind_shelf(source: &dyn Source, key: &str, page: usize) -> Result<Option<(Vec<AppSummary>, bool)>> {
    if page > 1 {
        return Ok(None);
    }
    Ok(source.browse(key, None, KIND_SHELF).map(|browsed| (browsed.apps, true)))
}

const KIND_SHELF: usize = 24;

/// A name, or what was typed to find one, as the two are compared: in small letters, and
/// without what is typed in more than one way or not at all ("Miller’s", "Millers",
/// "Copper Tides™").
pub(crate) fn searched(text: &str) -> String {
    text.chars()
        .filter(|c| !matches!(c, '\'' | '’' | '‘' | 'ʼ' | '`' | '´' | '™' | '®' | '©'))
        .flat_map(char::to_lowercase)
        .collect()
}

/// The address an app of the person's opens at in a browser, by its id and its name: a
/// website, or a game in Xbox Cloud Gaming. `None` for anything that is on the device.
pub fn in_a_browser(id: &str, name: &str) -> Option<String> {
    let id = crate::model::AppId::parse(id)?;
    match id.source {
        SourceKind::Web => Some(web::address(&id.key)),
        SourceKind::XboxCloud => Some(xcloud::address(&id.key, name)),
        _ => None,
    }
}

/// What a search of a source looks through.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Searches {
    Everything,
    /// Only what the person's account there owns.
    Owned,
    /// Nothing until the person signs in, and then what they own.
    NothingSignedOut,
}

pub trait Source: Send + Sync {
    fn kind(&self) -> SourceKind;

    /// Names of what is on the device that this source would know as its own (a
    /// distribution's installed packages). Empty for sources that cannot tell.
    fn installed_names(&self) -> Vec<String> {
        Vec::new()
    }

    /// The installed things of this source that are apps a person opens. Empty for
    /// sources that cannot tell.
    fn installed_apps(&self) -> Vec<OnDevice> {
        Vec::new()
    }

    /// One of its installed things, by its key: the version that is installed, and the
    /// app-menu entry that starts it where it has one. `None` where it is not
    /// installed, or the source cannot tell.
    fn on_device(&self, _key: &str) -> Option<(String, Option<std::path::PathBuf>)> {
        None
    }

    /// Is this source relevant on that machine at all? (The AUR only on Arch.)
    fn available_on(&self, platform: &Platform) -> bool;

    /// Can its pages at least be read there? A store of computer games has nothing to
    /// install on a phone, and yet the games the person has at it may be shown there, with
    /// their pictures, facts and reviews, to be played on their computer.
    fn readable_on(&self, platform: &Platform) -> bool {
        self.available_on(platform)
    }

    fn search(&self, query: &str, limit: usize) -> Result<Vec<AppSummary>>;

    /// The same, and whether that is all it has to say. A source that keeps quiet about a
    /// search that failed, since the person can do nothing about it, says so here: what it
    /// did not find may still be there, and is not to be called missing (see `absent`).
    fn search_in_full(&self, query: &str, limit: usize) -> Result<(Vec<AppSummary>, bool)> {
        self.search(query, limit).map(|hits| (hits, true))
    }

    /// How far a search of this source goes just now. Most have everything they list
    /// searched; a client says so where one has not (see [`Searches`]).
    fn searches(&self) -> Searches {
        Searches::Everything
    }

    /// Games people make today for an old console, by the console's key (see
    /// `retro::systems`), each one its maker gives away. Empty where the source has no
    /// such list.
    fn console_games(&self, _system: &str, _limit: usize) -> Vec<AppSummary> {
        Vec::new()
    }

    /// The same, by which nothing may be asked of the sources that the person has switched
    /// `off`: World of Warcraft's add-ons are projects on GitHub.
    fn search_without(&self, query: &str, limit: usize, _off: &[SourceKind]) -> Result<(Vec<AppSummary>, bool)> {
        self.search_in_full(query, limit)
    }

    /// What its build script downloads from and runs, for a package that is built
    /// on this computer (see `guard`). `None` for everything else.
    fn build(&self, _key: &str) -> Option<crate::guard::Build> {
        None
    }

    /// What the source files this app under, in its own words: categories, topics,
    /// keywords, genres. Empty where it says nothing of the kind.
    fn tags(&self, _key: &str) -> Vec<String> {
        Vec::new()
    }

    /// The words a person would use for what kind of thing it is, most telling first,
    /// as many as the source has (see `tags::shown`, which keeps the few to show):
    /// its `tags` unless the source has better (Steam's players' tags, in the person's
    /// language).
    fn shown_tags(&self, key: &str) -> Vec<String> {
        self.tags(key)
    }

    /// Other apps the source files under the same kind as this one, most used
    /// first: what someone weighing this app might choose instead. Empty for a
    /// source that does not say what kind of thing an app is.
    fn similar(&self, _key: &str, _limit: usize) -> Vec<AppSummary> {
        Vec::new()
    }

    /// What this source files under a kind of app (a category's key), or under a kind
    /// of game (`game`, a key of `categories::GAME_KINDS`, with `key` "games"), in its
    /// own order, and in a few words what that order is ("Popular on Flathub"). `None`
    /// where it cannot list a kind, or has nothing of this one.
    fn browse(&self, _key: &str, _game: Option<&str>, _limit: usize) -> Option<Browsed> {
        None
    }

    /// The games this source files under a tag, given in English ("Story Rich"), those that
    /// answer it best first (see `tagged::worth`). Empty where it files no games by tag, or
    /// does not know this one.
    fn filed_under(&self, _tag: &str, _limit: usize) -> Vec<AppSummary> {
        Vec::new()
    }

    /// The English for a tag as this source shows it to the person ("Komplexe Handlung" is
    /// "Story Rich"), where it is one of its own.
    fn tag_in_english(&self, _tag: &str) -> Option<String> {
        None
    }

    /// Could `browse` find anything of this kind, as far as can be told without asking
    /// anyone? Decides which categories are offered, so it has to be quick.
    fn lists_kind(&self, _key: &str) -> bool {
        false
    }

    fn summary(&self, key: &str) -> Result<AppSummary>;

    /// The same with the day it came out ("" where that is not known), asking this source
    /// alone: for an app that is only passed by.
    fn glance(&self, key: &str) -> Result<(AppSummary, String)> {
        self.summary(key).map(|app| (app, String::new()))
    }

    /// Whether an app is for adults only, and the youngest age it is for, where this
    /// source's lists do not say so and its page does. `None`: the lists say it.
    fn age_on_its_page(&self, _key: &str) -> Result<Option<(bool, Option<u8>)>> {
        Ok(None)
    }

    /// Do its lists leave out an app's age, which its page tells (see `age_on_its_page`)?
    fn lists_tell_no_age(&self) -> bool {
        false
    }

    /// The addresses an app's entry names (its home page, its code, its licence) that
    /// a search's hit does not carry: what says whether a project on a code host is
    /// this app's own (see `merge::same_project`). Empty for a source whose hits have
    /// them already, or that names none.
    fn addresses(&self, _key: &str) -> Vec<String> {
        Vec::new()
    }

    /// What a project calls each of its releases, beside the release's version: a list that
    /// points at the project may tell the releases of its app by that. As many as it was
    /// `among`, at least. Empty where none has a name.
    fn release_titles(&self, _key: &str, _among: usize) -> Result<Vec<(String, String)>> {
        Ok(Vec::new())
    }

    /// What each of these costs now, for a watch on prices: the key, the price as the
    /// store words it, and the cut, for each the store answered for. A key left out
    /// was not answered (which is not "not on sale"). Stores that sell things ask only
    /// for prices, many at once; this asks for each one's summary.
    fn prices(&self, keys: &[String]) -> Vec<(String, Option<String>, Option<crate::model::Discount>)> {
        keys.iter()
            .filter_map(|key| {
                let app = self.summary(key).ok()?;
                Some((key.clone(), app.price, app.discount))
            })
            .collect()
    }

    /// What these are called: each key with its name, or with an empty one where the
    /// store answered and does not know it. A key left out was not answered. Stores that can say many at once do; this asks
    /// for each one's summary.
    fn names(&self, keys: &[String]) -> Vec<(String, String)> {
        keys.iter().filter_map(|key| Some((key.clone(), self.summary(key).ok()?.name))).collect()
    }

    /// How these apps are played, asked in as few requests as the source can, and
    /// noted where every page asks it (see `merge::driven`): for apps known from
    /// the person's library alone, which no list of the source's has described.
    /// What people think of them is noted with it (see `merge::rating_noted`).
    /// Says how many something was found of. None by default.
    fn note_controls(&self, _keys: &[String]) -> usize {
        0
    }

    /// Where these apps' pictures are, for a store whose pictures have addresses
    /// that only it can give (Steam's newer games): each key with its picture's
    /// address. A key left out has none that is known; most stores give every
    /// picture's address with the app, and have nothing to add here.
    fn art(&self, _keys: &[String]) -> Vec<(String, String)> {
        Vec::new()
    }

    /// Newest first.
    fn releases(&self, key: &str) -> Result<Vec<Release>>;

    /// When every search hit is installable wherever the source is available, and
    /// already carries its version, return what would be installed (e.g. "AUR
    /// package"). The catalog then skips the per-hit release lookup: one request per
    /// search instead of one per result.
    fn search_hits_are_final(&self) -> Option<&'static str> {
        None
    }

    /// Get ready for searching, apart from any search: what a search would otherwise
    /// wait for (winget's index, the package manager's lists) is fetched or read now.
    /// May take seconds: not for the thread that draws.
    fn warm_up(&self) {}

    /// Can it be asked for a summary now without a long list being read first, on the
    /// thread that asks? What `warm_up` reads, where it reads any. (Not whether the
    /// network is waited for: most sources ask it for every summary.)
    fn ready(&self) -> bool {
        true
    }

    /// Where a file of the project itself (`docs/main.png`, from its top) can be fetched
    /// from as it is now. Only code hosts have such files.
    fn file_address(&self, _key: &str, _path: &str) -> Option<String> {
        None
    }

    /// Where what this source goes by for the app can be read as it is written: a
    /// shared recipe, on GitHub. None for anything else.
    fn written_at(&self, _key: &str) -> Option<String> {
        None
    }

    /// The project's own description of itself (its README), as Markdown, when the
    /// source has one. Costs a request, so it is asked for separately from details.
    fn about(&self, _key: &str) -> Result<Option<String>> {
        Ok(None)
    }

    /// What the app's makers have written lately for the people who use it, newest
    /// first (a game's announcements on Steam). Empty where the source has no such
    /// thing, which is most of them.
    fn news(&self, _key: &str) -> Vec<crate::model::News> {
        Vec::new()
    }

    /// What there is to add to an app, as the store lists it: each an entry of its
    /// own, whose page is opened like any other. A game's DLC, with its name and
    /// price; on Flathub an app's add-ons (another Proton for Steam, a plugin), which
    /// cost nothing. Empty for anything that has none.
    fn add_ons(&self, _key: &str) -> Vec<AppSummary> {
        Vec::new()
    }

    /// The game or app this is an add-on to, when it is one: it is of no use
    /// without it.
    fn add_on_to(&self, _key: &str) -> Option<AppSummary> {
        None
    }

    /// What other players made for this game and published here, most used first: each an
    /// add-on of its own, with a page; and whether that is all there is, by what the site
    /// answered and not by what was left out of that here. (What the game's own makers add is
    /// [`Source::add_ons`].)
    fn community_add_ons(&self, _game: &crate::model::AppId, limit: usize) -> Result<crate::addons::Community> {
        Ok(crate::addons::Community::first_of(Vec::new(), limit))
    }

    /// The other source that those of this game are had from, where that is one: they are not
    /// asked for where the person has switched it off.
    fn made_at(&self, _game: &crate::model::AppId) -> Option<SourceKind> {
        None
    }

    /// The file of one of those to install, of this version or the newest, and where in
    /// the game it goes.
    fn add_on_package(&self, _key: &str, _version: Option<&str>) -> Result<crate::addons::Package> {
        Err(crate::error::Error::Unsupported(format!("{} has no add-ons for games", self.kind().label())))
        // (not shown)
    }

    /// The same for an add-on of an app: what to hand to the app, which puts it in itself.
    fn extension(&self, _key: &str, _version: Option<&str>) -> Result<crate::addons::apps::Extension> {
        Err(crate::error::Error::Unsupported(format!("{} has no add-ons for apps", self.kind().label())))
        // (not shown)
    }

    /// What the store ticks off on its page besides what the summary says (see `marks`),
    /// from the answer the summary is made of. Empty where it ticks nothing off.
    fn marks(&self, _key: &str) -> Vec<crate::marks::Mark> {
        Vec::new()
    }

    /// What the app asks of a computer with this system, where its store says. `None`
    /// where it says nothing, or the app is not for that system.
    fn needs(&self, _key: &str, _os: crate::platform::Os) -> Option<crate::needs::Needs> {
        None
    }

    /// Videos the source publishes for the app (Steam's trailers).
    fn videos(&self, _key: &str) -> Vec<crate::model::Video> {
        Vec::new()
    }

    /// Before an app is said to have no newer version: whether what the source says of it
    /// is from now, with the reason where it is not (a copy kept from before). One that
    /// can be brought up to date is, first, which may take seconds.
    fn up_to_date(&self, _key: &str) -> Result<()> {
        Ok(())
    }

    /// The other packages this source may have of the same app, packaged another way
    /// ("brave" and "brave-bin"): asked for by name, and not yet known to be the same app
    /// (see `merge::same_app`). Empty for a source that has one package of each app.
    fn packagings(&self, _key: &str) -> Vec<AppSummary> {
        Vec::new()
    }

    /// The newest version the source has of each of these, for the ones it knows.
    /// One at a time unless the source can be asked about several at once.
    fn versions(&self, keys: &[String]) -> Vec<(String, String)> {
        keys.iter().filter_map(|key| Some((key.clone(), self.summary(key).ok()?.version?))).collect()
    }

    /// What the source says of this one app's safety, beyond what holds for
    /// everything it carries (the files a Flatpak asks to reach).
    fn safety(&self, _key: &str) -> Vec<crate::safety::Fact> {
        Vec::new()
    }

    /// Addresses of screenshots the source itself publishes for the app.
    fn pictures(&self, _key: &str) -> Vec<String> {
        Vec::new()
    }

    /// The store's own artwork for the top of an app's page: a wide picture to fill
    /// it (Steam's library hero, GOG's background) and a tall one (Steam's library
    /// capsule, GOG's box art). Addresses only: nothing is fetched to say them, or
    /// nothing more than the source already asks for its page.
    fn page_art(&self, _key: &str) -> crate::model::Art {
        crate::model::Art::default()
    }

    /// For sources made of several named places (repositories): their names.
    /// Ready-made lists the source keeps (most popular, trending, ...), each with a title.
    /// Fetched over the network; a source without any returns nothing.
    fn collections(&self, _limit: usize) -> Vec<(String, Vec<AppSummary>)> {
        Vec::new()
    }

    /// The games this store gives away for a while (see [`crate::giveaways`]), what it puts
    /// first being first. Not what the person's account there has already, where that is
    /// known. Fetched over the network; nothing where the store does not answer.
    fn giveaways(&self, _limit: usize) -> Vec<crate::giveaways::Giveaway> {
        Vec::new()
    }

    /// More such lists, which cost enough to fetch (megabytes) that they are asked for
    /// only once the person has come to where they would be shown: the end of the
    /// home page. Nothing by default.
    fn later_collections(&self, _limit: usize) -> Vec<(String, Vec<AppSummary>)> {
        Vec::new()
    }

    /// The home page goes on for as long as its sources have something to add: this
    /// is the source's `step`th helping (1, 2, 3 …) of rows for its end, asked for
    /// each time the person comes to the end of what is there. One request at most.
    /// `Ok(None)` says there is no more and never will be: the source is not asked
    /// again. `Err` says it could not be had this time: asked again later. A helping
    /// may be empty (a page of games none of which run here), and the next is then
    /// asked for. A row's title may repeat from helping to helping: whoever shows
    /// the rows tells them apart.
    ///
    /// By default: [`Source::later_collections`] once, and then no more. A source
    /// with lists to take in turn names them instead ([`Source::shelves`]), and this
    /// is not asked.
    fn more(&self, step: usize, limit: usize) -> Result<Option<Rows>> {
        if step > 1 {
            return Ok(None);
        }
        let lists = self.later_collections(limit);
        Ok((!lists.is_empty()).then_some(lists))
    }

    /// The lists this source has for the end of the home page, taken in turn (see
    /// [`crate::shelves`]). None by default: then [`Source::more`] is asked.
    fn shelves(&self) -> Vec<crate::shelves::Shelf> {
        Vec::new()
    }

    /// One page (1, 2 …) of one of [`Source::shelves`], named by its key, and
    /// whether it was that list's last. One request at most. `Ok(None)`: the list
    /// has no such page (it has ended). A page may hold nothing that runs here, and the
    /// list goes on. `Err`: it could not be had this time, and is asked for again.
    fn shelf(&self, key: &str, page: usize) -> Result<Option<(Vec<AppSummary>, bool)>> {
        let _ = (key, page);
        Ok(None)
    }

    /// One of those lists by its title, as long as the source can make it: a category
    /// to browse in full, where [`Source::collections`] gives a home page's few.
    fn collection(&self, title: &str, limit: usize) -> Vec<AppSummary> {
        self.collections(limit).into_iter().find(|(name, _)| name == title).map(|(_, apps)| apps).unwrap_or_default()
    }

    /// What people wrote about the app at this source, the most helpful first, where
    /// the source publishes that. Costs a request.
    fn reviews(&self, _key: &str) -> Vec<crate::ratings::Review> {
        Vec::new()
    }

    /// The same for someone who reads `language` (one of Crumpet Market's, by its code):
    /// reviews in that language first, where the source can be asked for them, and
    /// in English to fill up where there are few. A source that cannot tell gives
    /// what it has.
    fn reviews_in(&self, key: &str, _language: &str) -> Vec<crate::ratings::Review> {
        self.reviews(key)
    }

    /// More of them, after those already given: `mark` is what the last call gave
    /// back ("" after `reviews_in`). Returns the next reviews and the mark to ask
    /// with next; an empty mark says there are no more. A source that gives all it
    /// has at once has no more.
    fn reviews_after(&self, _key: &str, _language: &str, _mark: &str) -> (Vec<crate::ratings::Review>, String) {
        (Vec::new(), String::new())
    }

    /// What people who do not like the app wrote about it, the most helpful first. From
    /// the reviews it gives anyway, unless the source can be asked for these alone.
    fn reviews_against(&self, key: &str, language: &str) -> Vec<crate::ratings::Review> {
        let mut all = self.reviews_in(key, language);
        all.retain(|review| review.likes_it() == Some(false));
        all
    }

    /// Say of those of these apps that are games which kind each is, where the source's
    /// own search does not. Costs a few dozen small requests, once.
    fn file_games(&self, _apps: &mut [AppSummary]) {}

    /// How a game stands with those who play it (see [`crate::standing`]), for someone
    /// who reads `language`. Costs a few requests.
    fn standing(&self, _key: &str, _language: &str) -> crate::standing::Standing {
        crate::standing::Standing::default()
    }

    fn origins(&self) -> Vec<String> {
        Vec::new()
    }
}

/// A path in an address, each of its parts encoded and the slashes left.
pub(crate) fn path_encode(path: &str) -> String {
    path.split('/').map(crate::http::url_encode).collect::<Vec<_>>().join("/")
}

/// Add up per-file download counts. `None` when no file has one, which is "not
/// counted here" and must not be read as "never downloaded".
pub(crate) fn counted(counts: impl Iterator<Item = Option<u64>>) -> Option<u64> {
    let known: Vec<u64> = counts.flatten().collect();
    (!known.is_empty()).then(|| known.iter().sum())
}

/// How a Linux package would be named for an app someone typed the name of: with
/// hyphens between its words ("vmware-workstation", "balena-etcher"), run together
/// ("7zip" for "7-Zip"), and with "pp" for two pluses ("xournalpp").
pub(crate) fn package_spellings(typed: &str) -> Vec<String> {
    let typed = typed.trim().replace("++", "pp");
    let words = |text: &str| -> Vec<String> {
        let parts = text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty());
        parts.map(str::to_lowercase).collect()
    };
    let mut names = Vec::new();
    for name in [words(&typed).join("-"), words(&typed).concat(), words(&crate::merge::spoken_name(&typed)).join("-")] {
        if !name.is_empty() && !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

#[cfg(test)]
mod each_tests {
    #[test]
    fn lists_taken_in_turn_give_one_from_each_until_all_are_used_up() {
        let lists = vec![vec![1, 2, 3].into_iter(), vec![].into_iter(), vec![10, 20].into_iter()];
        assert_eq!(super::in_turn(lists).collect::<Vec<i32>>(), [1, 10, 2, 20, 3]);
    }

    use serde::Deserialize;

    #[derive(Deserialize)]
    struct Found {
        #[serde(default, deserialize_with = "super::each")]
        items: Vec<Item>,
    }

    #[derive(Deserialize)]
    struct Item {
        name: String,
        size: u64,
    }

    #[test]
    fn one_result_in_a_changed_shape_costs_that_result_only() {
        let answer = r#"{"items": [{"name": "a", "size": 1}, {"name": "b", "size": "big"}, {"name": "c", "size": 3}]}"#;
        let found: Found = serde_json::from_str(answer).unwrap();
        let names: Vec<&str> = found.items.iter().map(|item| item.name.as_str()).collect();
        assert_eq!(names, ["a", "c"]);
        assert_eq!(found.items.iter().map(|item| item.size).sum::<u64>(), 4);
        // Not a list at all is still an answer that cannot be read.
        assert!(serde_json::from_str::<Found>(r#"{"items": "nothing"}"#).is_err());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::AppId;
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

    /// F-Droid's games are 17 lists: several are asked for at once, and still
    /// come in their order.
    #[test]
    fn the_lists_of_one_kind_are_read_together_and_kept_in_order() {
        let names: Vec<String> = (0..20).map(|n| format!("list {n}")).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let (now, most) = (AtomicUsize::new(0), AtomicUsize::new(0));
        let lists = read_lists(&names, |name| {
            most.fetch_max(now.fetch_add(1, SeqCst) + 1, SeqCst);
            // The first asked for is the last to answer.
            std::thread::sleep(std::time::Duration::from_millis(if name == names[0] { 200 } else { 20 }));
            now.fetch_sub(1, SeqCst);
            vec![AppSummary::new(AppId::new(SourceKind::FDroid, name), name)]
        });
        let read: Vec<String> = in_turn(lists).map(|app| app.name).collect();
        assert_eq!(read, names);
        let most = most.into_inner();
        assert!((2..=LISTS_AT_ONCE).contains(&most), "{most} at once");
    }
}
