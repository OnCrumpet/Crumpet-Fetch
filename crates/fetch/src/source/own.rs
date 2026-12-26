//! Sources the person adds themselves: a list of apps kept on their own server or
//! storage.
//!
//! Anyone can publish apps for the store without asking anybody: write a small JSON
//! file saying what the apps are and where their files live, and put it wherever it
//! can be fetched (a web server, a NAS, an object-storage bucket, a file in a
//! repository). Adding its address in Settings makes those apps searchable and
//! installable like any others, with their own row on the home page.
//!
//! The file (the format is in `docs/OWN-SOURCES.md`):
//!
//! ```json
//! { "name": "My apps",
//!   "apps": [ { "id": "my-tool", "name": "My Tool", "summary": "What it does",
//!               "releases": [ { "version": "1.2.0", "date": "2026-11-01",
//!                               "files": [ { "url": "my-tool-1.2.0-x86_64.AppImage",
//!                                            "sha256": "…" } ] } ] } ] }
//! ```
//!
//! Which file suits the device is worked out from its name, exactly as for a release
//! on a code host. Nobody but its owner vouches for such a source, and the store
//! says so where it is added.

use super::live::{self, AddedStore, Live};
use super::signed::Places;
use super::Source;
use crate::error::{Error, Result};
use crate::http::Http;
use crate::model::{AppId, AppSummary, Asset, Release, SourceKind};
use crate::platform::Platform;
use crate::plugins::Kind;
use crate::recipe::{self, Known, Recipe};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// One source the person added: what they call it and where its file is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Added {
    pub name: String,
    pub url: String,
    /// The key the person agreed to, for a store that signs its lists (see
    /// `source::signed`): `url` is then its `crumpet-store.json`. Empty for a plain list.
    pub key: String,
    /// Switched off: its apps are in no search and on no page of lists. One can still be
    /// opened by its link, and what is installed from it still gets its updates.
    pub off: bool,
    /// The kind of plugin it was added as, for one that somebody shared
    /// (`crate::plugins`). It has to stay that kind, and what it names has to be on a
    /// website: its maker may change it at any time, or somebody who took over their
    /// account. `None`: the person gave the address themselves, and it may well be of
    /// something at home.
    pub plugin: Option<Kind>,
}

impl Added {
    /// What a signed store is known by for all that is kept of it (see `signed::id`).
    pub fn id(&self) -> String {
        super::signed::id(&self.url, &self.key)
    }
}

/// The version of the list's format this reads. A list that names none is the first.
pub const FORMAT: u32 = 1;

#[derive(Debug, Clone, Deserialize)]
struct File {
    #[serde(default)]
    format: u32,
    #[serde(default)]
    name: String,
    #[serde(default, deserialize_with = "super::each")]
    apps: Vec<App>,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct App {
    id: String,
    name: String,
    #[serde(default)]
    summary: String,
    #[serde(default)]
    author: String,
    #[serde(default)]
    homepage: String,
    #[serde(default)]
    license: Option<String>,
    #[serde(default)]
    icon: Option<String>,
    #[serde(default)]
    description: Option<String>,
    /// Kinds of app, by the keys of `categories` ("video", "games").
    #[serde(default, deserialize_with = "super::each")]
    categories: Vec<String>,
    #[serde(default, deserialize_with = "super::each")]
    screenshots: Vec<String>,
    /// The youngest age it is for.
    #[serde(default)]
    min_age: Option<u8>,
    #[serde(default)]
    links: Links,
    /// What it costs, as the store writes it ("€4.99"). Empty for one that is free.
    #[serde(default)]
    price: String,
    /// The page to buy it at.
    #[serde(default)]
    buy: String,
    #[serde(default)]
    releases: Vec<Version>,
    /// The address its own addresses are beside: the list's.
    #[serde(skip)]
    base: String,
    /// How to find its files on its maker's website, for one from a list of recipes.
    #[serde(skip)]
    recipe: Option<Box<Recipe>>,
}

impl App {
    fn of_recipe(recipe: Recipe, base: &str) -> App {
        App {
            id: recipe.id.clone(),
            name: recipe.name.clone(),
            summary: recipe.summary.clone(),
            author: recipe.author.clone(),
            homepage: recipe.homepage.clone(),
            license: recipe.license.clone(),
            icon: recipe.icon.clone(),
            categories: recipe
                .category
                .as_deref()
                .and_then(crate::categories::find)
                .map(|category| category.key.to_string())
                .into_iter()
                .collect(),
            base: base.to_string(),
            recipe: Some(Box::new(recipe)),
            ..Default::default()
        }
    }
}

/// The app's other pages.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct Links {
    bugs: String,
    donate: String,
    source: String,
    help: String,
}

#[derive(Debug, Clone, Deserialize)]
struct Version {
    version: String,
    #[serde(default)]
    date: String,
    #[serde(default)]
    notes: String,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    files: Vec<Download>,
}

#[derive(Debug, Clone, Deserialize)]
struct Download {
    url: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    sha256: Option<String>,
    #[serde(default)]
    size: u64,
}

/// What a file's address must be to be fetched at all: https or http. (Plain http
/// on the internet is asked about before anything is fetched: see `crate::http`.)
pub fn valid_address(url: &str) -> bool {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"));
    rest.is_some_and(|rest| {
        let host = rest.split(['/', '?', '#']).next().unwrap_or("");
        !host.is_empty() && !host.contains('@') && url.len() < 600 && url.chars().all(|c| c.is_ascii_graphic())
    })
}

/// A short name for a source in app ids, from what it is called: "My apps" is `my-apps`.
pub fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars().flat_map(char::to_lowercase) {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let out = out.trim_end_matches('-').chars().take(32).collect::<String>();
    if out.is_empty() {
        "source".to_string()
    } else {
        out
    }
}

/// What to call a new source so that its short name is one none of `taken` has: `name`
/// itself, else "name 2", "name 3" and so on. Two sources by one short name would
/// have their apps taken for each other's. A long name is cut before the number is
/// added, since the short name has no room for what comes after its 32 letters.
pub fn free_name(name: &str, taken: &[&str]) -> String {
    let used: Vec<String> = taken.iter().map(|name| slug(name)).collect();
    if !used.contains(&slug(name)) {
        return name.to_string();
    }
    let mut short = name.trim().to_string();
    while slug(&format!("{short}-1")).len() > 26 {
        short.pop();
    }
    let short = short.trim_end();
    // (Of one more try than there are names, one is free.)
    (2..taken.len() + 3)
        .map(|n| format!("{short} {n}"))
        .find(|one| !used.contains(&slug(one)))
        .unwrap_or_else(|| name.to_string())
}

/// The checksum an author gave for a file: 64 hexadecimal digits, also as recipes
/// write it with `sha256:` in front. None where what they gave is something else; a
/// blank is nothing given.
fn checksum(given: Option<&str>) -> Option<Option<String>> {
    let given = given.unwrap_or_default().trim().to_lowercase();
    let hex = given.strip_prefix("sha256:").unwrap_or(&given).trim();
    if hex.is_empty() {
        return Some(None);
    }
    (hex.len() == 64 && hex.chars().all(|c| c.is_ascii_hexdigit())).then(|| Some(format!("sha256:{hex}")))
}

/// An address in the file made whole against the file's own: a bare file name sits
/// beside it, `/x` at its server's root. Only http and https come out.
pub(crate) fn whole(base: &str, given: &str) -> Option<String> {
    let url = if given.starts_with("https://") || given.starts_with("http://") {
        given.to_string()
    } else if given.contains("://") || given.starts_with("//") {
        return None;
    } else if let Some(rooted) = given.strip_prefix('/') {
        let scheme_end = base.find("://")? + 3;
        let host_end = base[scheme_end..].find('/').map(|at| scheme_end + at).unwrap_or(base.len());
        format!("{}/{}", &base[..host_end], rooted)
    } else {
        // Beside the list: everything up to its last slash, or the server's root when
        // the list sits there with no path at all.
        let after_scheme = base.find("://")? + 3;
        match base.rfind('/').filter(|at| *at >= after_scheme) {
            Some(at) => format!("{}{given}", &base[..=at]),
            None => format!("{base}/{given}"),
        }
    };
    valid_address(&url).then_some(url)
}

/// The recipes on somebody's list (see `recipe::from_outside`), or why there are none.
fn recipes_of(text: &str, known: &Known) -> Result<recipe::FromOutside> {
    if let Some(found) = recipe::from_outside(text, known) {
        return Ok(found);
    }
    let many = crate::published::entries(text, "recipes").is_some(); // (not shown)
    Err(match many {
        true => crate::told::Told::new("This list has too many recipes.")
            .detail(format!("Crumpet Market reads lists of up to {} recipes.", recipe::MOST)),
        false => crate::told::Told::new("This list of recipes needs a newer Crumpet Market."),
    }
    .into())
}

/// Fetch a source's file and say what it calls itself and how many apps it lists.
/// For adding one: a file that is not such a list is refused here, with the reason.
pub fn look(http: &dyn Http, url: &str) -> Result<(String, usize)> {
    if !valid_address(url) {
        return Err(Error::Unsupported("That is not a web address. It should start with https://.".into()));
    }
    let text = http.get(url)?;
    let shelf = recipe::is_shelf(&text);
    let known = if shelf { Known::now(http, true) } else { Arc::default() };
    let file = parsed(&text, url, &known)?;
    let apps = file.apps.iter().filter(|app| usable(app)).count();
    if apps == 0 && shelf {
        return Err(crate::told::Told::new("None of the recipes on this list can be used.")
            .detail("Each was left out: it can't be read, names something other than a website, or uses the name of an app Crumpet Market already has a recipe for.")
            .into());
    }
    if apps == 0 {
        return Err(Error::Unsupported(
            "That file lists no apps Crumpet Market can use. Each needs an id, a name and at least one release with a file."
                .into(),
        ));
    }
    let host = url.split("://").nth(1).unwrap_or("").split('/').next().unwrap_or("");
    let name = if file.name.trim().is_empty() { host.to_string() } else { file.name.trim().chars().take(60).collect() };
    Ok((name, apps))
}

fn parsed(text: &str, address: &str, known: &Known) -> Result<File> {
    if recipe::is_shelf(text) {
        let (recipes, _) = recipes_of(text, known)?;
        let apps = recipes.into_iter().map(|recipe| App::of_recipe(recipe, address)).collect();
        let name = serde_json::from_str::<serde_json::Value>(text).ok();
        let name = name.and_then(|file| file["name"].as_str().map(str::to_string)).unwrap_or_default();
        return Ok(File { format: FORMAT, name, apps });
    }
    let mut file = serde_json::from_str::<File>(text).map_err(|_| {
        Error::Parse(
            "That address did not give a list of apps in the form Crumpet Market reads (see docs/OWN-SOURCES.md)."
                .into(),
        )
    })?;
    if file.format > FORMAT {
        return Err(crate::told::Told::new("This list of apps needs a newer Crumpet Market.")
            .detail(format!("It is written in format {}, and this version reads up to {FORMAT}.", file.format))
            .into());
    }
    file.apps.iter_mut().for_each(|app| app.base = address.to_string());
    Ok(file)
}

/// What is wrong with a list, for whoever keeps it: a line for each thing that would
/// be left out or shown other than they mean it. `signed`: it is part of a store that
/// signs, where every file needs its checksum.
pub fn problems(text: &str, address: &str, signed: bool) -> Vec<String> {
    let whole_file = match parsed(text, address, Known::bundled()) {
        Ok(file) => file,
        Err(e) => return vec![e.told("").summary],
    };
    let mut found = Vec::new();
    if recipe::is_shelf(text) {
        found.extend(recipe::list_problems(text, crate::published::VERSION));
        for (name, why) in recipe::from_outside(text, Known::bundled()).map(|(_, out)| out).unwrap_or_default() {
            let why = match why {
                // (Said by the line above, and better.)
                recipe::LeftOut::Unreadable => continue,
                recipe::LeftOut::Network => "a host must be a website's name, not a number or one on a home network", // (not shown)
                recipe::LeftOut::FalseName => "there is a shared recipe for an app of that name", // (not shown)
            };
            found.push(format!("{name}: {why}"));
        }
        if signed {
            let why = "a signed store can't have recipes: it signs the checksum of each file"; // (not shown)
            found.push(why.into());
        }
        return found;
    }
    let written = serde_json::from_str::<serde_json::Value>(text).ok();
    let written = written.and_then(|file| file["apps"].as_array().map(Vec::len)).unwrap_or(0);
    if written > whole_file.apps.len() {
        let odd = "apps have no id or name, or are not written as an app"; // (not shown)
        found.push(format!("{} {odd}", written - whole_file.apps.len()));
    }
    let mut seen = std::collections::HashSet::new();
    for app in &whole_file.apps {
        let mut say = |what: String| found.push(format!("{}: {what}", app.id));
        if !seen.insert(app.id.to_lowercase()) {
            let why = "another app has the same id"; // (not shown)
            say(why.into());
        }
        if !usable(app) {
            let why = "left out: its id has other letters than a-z, 0-9, - _ and ., or it has no release with a file"; // (not shown)
            say(why.into());
        }
        for key in app.categories.iter().filter(|key| crate::categories::by_key(key).is_none()) {
            let known: Vec<&str> = crate::categories::ALL.iter().map(|category| category.key).collect();
            say(format!(
                "no category \"{key}\"; there are {}", // (not shown)
                known.join(", ")
            ));
        }
        let page = whole(address, &app.buy).filter(|page| page.starts_with("https://"));
        if !app.price.trim().is_empty() && (app.buy.is_empty() || page.is_none()) {
            let why = "it has a price, and no page to buy it at (\"buy\", an https:// address)"; // (not shown)
            say(why.into());
        }
        if !app.price.trim().is_empty() && !signed {
            let why = "it has a price: people who bought it can only have it from a signed store"; // (not shown)
            say(why.into());
        }
        let pictures = app.icon.iter().chain(&app.screenshots);
        for url in pictures.filter(|url| whole(address, url).is_none_or(|url| !url.starts_with("https://"))) {
            say(format!(
                "the picture {url} is not at an https:// address, and is not shown" // (not shown)
            ));
        }
        for file in app.releases.iter().flat_map(|release| &release.files) {
            let Some(url) = whole(address, &file.url) else {
                say(format!(
                    "the file {} has no address that can be used", // (not shown)
                    file.url
                ));
                continue;
            };
            let from_url = url.split(['?', '#']).next().unwrap_or("").rsplit('/').next().unwrap_or("").to_string();
            let name = file.name.clone().unwrap_or(from_url);
            if crate::asset::classify(&name).is_none() {
                say(format!(
                    "nothing can tell from the name {name} what the file is for" // (not shown)
                ));
            }
            match (checksum(file.sha256.as_deref()), signed) {
                (None, _) => say(format!("{name}'s sha256 is not one, and it is left out")), // (not shown)
                (Some(None), true) => say(format!("{name} has no sha256, and is left out")), // (not shown)
                (Some(None), false) => say(format!("{name} has no sha256, so its download can't be checked")), // (not shown)
                _ => {}
            }
        }
    }
    found
}

/// Of a signed store, only the files whose checksum it signed: for any other, its
/// signature would say nothing.
fn only_with_checksums(app: &mut App) {
    for release in &mut app.releases {
        release.files.retain(|file| checksum(file.sha256.as_deref()).flatten().is_some());
    }
}

/// An app that is sold, for somebody who has not bought it: in place of its files, for
/// each system they are for, the page to buy it at.
fn for_sale(added: &Added, app: &App) -> Vec<Release> {
    use crate::asset::{classify, AssetInfo, Format, TargetArch, TargetOs};
    let page = whole(&app.base, &app.buy).filter(|page| page.starts_with("https://") && may_name(added, page));
    let Some(page) = page else { return Vec::new() };
    let mut releases = Vec::new();
    for release in &app.releases {
        let mut systems: Vec<TargetOs> = Vec::new();
        for file in &release.files {
            let last = file.url.split(['?', '#']).next().unwrap_or("").rsplit('/').next().unwrap_or("");
            let Some(info) = classify(file.name.as_deref().unwrap_or(last)) else { continue };
            if matches!(info.os, TargetOs::Known(_)) && !systems.contains(&info.os) {
                systems.push(info.os);
            }
        }
        let asset = |os| Asset {
            name: added.name.clone(),
            size: 0,
            url: live::to_buy(&page),
            digest: None,
            info: Some(AssetInfo {
                format: Format::StoreApp,
                os,
                arch: TargetArch::Unknown,
                libc: None,
                tv: false,
                debug: false,
                android: None,
            }),
            adds_source: None,
            classic: false,
        };
        releases.push(Release {
            version: release.version.clone(),
            published: release.date.clone(),
            prerelease: release.prerelease,
            downloads: None,
            notes: release.notes.clone(),
            assets: systems.into_iter().map(asset).collect(),
        });
    }
    releases
}

/// May this list have a file or a picture there? One somebody shared as a plugin has no
/// business on the person's own network.
fn may_name(added: &Added, url: &str) -> bool {
    added.plugin.is_none() || recipe::on_a_website(url)
}

/// What a store answers itself, held to websites too where somebody shared it.
fn held(added: &Added, live: Live) -> Live {
    match added.plugin {
        Some(_) => live.on_websites(),
        None => live,
    }
}

fn usable(app: &App) -> bool {
    let id_ok = !app.id.is_empty()
        && app.id.len() <= 80
        && !app.id.starts_with('.')
        && app.id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    id_ok && !app.name.trim().is_empty() && (app.recipe.is_some() || app.releases.iter().any(|r| !r.files.is_empty()))
}

/// The files a recipe names itself, as a release of no version in particular.
fn named(recipe: &Recipe) -> Option<Vec<Release>> {
    let (names, all) = recipe.known_names();
    let asset = |name: String| Asset {
        name,
        size: 0,
        url: String::new(),
        digest: None,
        info: None,
        adds_source: None,
        classic: false,
    };
    all.then(|| {
        vec![Release {
            version: "1.0".into(), // (not shown)
            published: String::new(),
            prerelease: false,
            downloads: None,
            notes: String::new(),
            assets: names.into_iter().map(asset).collect(),
        }]
    })
}

/// The websites a list of recipes names, and the recipes on it that are left out.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Recipes {
    pub hosts: Vec<String>,
    pub left_out: Vec<(String, recipe::LeftOut)>,
}

/// What to know of the list of recipes a plugin points at before it is added.
pub(crate) fn recipes_at(http: &dyn Http, url: &str) -> Result<Recipes> {
    let (recipes, left_out) = recipes_of(&http.get_only(url, &recipe::on_a_website)?.0, &Known::now(http, true))?;
    let hosts: BTreeSet<String> =
        recipes.iter().flat_map(|recipe| &recipe.hosts).map(|host| host.to_ascii_lowercase()).collect();
    Ok(Recipes { hosts: hosts.into_iter().collect(), left_out })
}

/// How long the answers of all the sources are waited for.
const WAIT_FOR_ALL: Duration = if cfg!(test) { Duration::from_secs(2) } else { Duration::from_secs(8) };

/// Every source the person added, as one source of apps. An app's id is
/// `own:<source>/<app>`.
#[derive(Clone)]
pub struct OwnSources {
    http: Arc<dyn Http>,
    added: Vec<Added>,
    /// Where signed stores' lists are kept (see `source::signed`).
    places: Option<Places>,
    /// For each signed store, by its id (see `Places::since`).
    since: BTreeMap<String, u64>,
    /// When a plain list could not be read anew, by its address: not asked again for each
    /// of its apps in a check for updates.
    failed: Arc<Mutex<BTreeMap<String, Instant>>>,
    /// The lists as they were last read, by address, each with the text it was read from:
    /// every search and every page asks for them again.
    lists: Arc<Mutex<BTreeMap<String, Kept>>>,
    /// What came of following a recipe whose website did not answer, by the app's key, for the
    /// next to ask: a check for updates asks for the same twice in a row.
    silent: Arc<Mutex<BTreeMap<String, Silent>>>,
    owned: Owned,
}

/// When a website did not answer, and what it said before that, or what went wrong.
type Silent = (Instant, std::result::Result<Vec<Release>, crate::told::Told>);

/// How long that is good for.
const SILENT_FOR: Duration = Duration::from_secs(20);

/// A list's text, the shared recipes' names it was held to, and the apps on it.
struct Kept {
    text: String,
    is_shelf: bool,
    known: Arc<Known>,
    apps: Vec<App>,
}

/// What the person bought at each store, by the store's short name: the ids of the apps.
pub type Owned = Arc<std::sync::RwLock<BTreeMap<String, BTreeSet<String>>>>;

impl OwnSources {
    pub fn new(http: Arc<dyn Http>, added: Vec<Added>) -> OwnSources {
        OwnSources {
            http,
            added,
            places: None,
            since: BTreeMap::new(),
            failed: Arc::default(),
            lists: Arc::default(),
            silent: Arc::default(),
            owned: Owned::default(),
        }
    }

    /// Keep what signed stores send in these folders.
    pub fn kept_in(mut self, places: Option<Places>) -> OwnSources {
        let signed = self.added.iter().filter(|added| !added.key.is_empty());
        let since = signed.filter_map(|added| Some((added.id(), places.as_ref()?.since(&added.url, &added.key))));
        self.since = since.collect();
        self.places = places;
        self
    }

    /// Take what the person bought from here, now and as it changes.
    pub fn owned_by(mut self, owned: Owned) -> OwnSources {
        self.owned = owned;
        self
    }

    fn signed<'a>(&'a self, added: &'a Added) -> super::signed::Store<'a> {
        super::signed::Store {
            name: &added.name,
            url: &added.url,
            key: &added.key,
            places: self.places.as_ref(),
            since: self.since.get(&added.id()).copied().unwrap_or(0),
            shared: added.plugin.is_some(),
        }
    }

    /// The connection to read one source's lists over: for one that somebody shared, to
    /// websites only.
    fn over(&self, added: &Added) -> Arc<dyn Http> {
        match added.plugin {
            Some(_) => Arc::new(recipe::Websites(self.http.clone())),
            None => self.http.clone(),
        }
    }

    /// What one of the stores answers itself. Nothing for a list that is not signed.
    fn live(&self, added: &Added) -> Live {
        match added.key.is_empty() {
            true => Live::default(),
            false => held(added, self.signed(added).live(self.over(added).as_ref()).unwrap_or_default()),
        }
    }

    /// The signed stores, each with what it answers itself.
    pub fn stores(&self) -> Vec<AddedStore> {
        let of = |added: &Added, live| AddedStore {
            slug: slug(&added.name),
            id: added.id(),
            name: added.name.clone(),
            live,
        };
        let signed = |added: &Added| !added.key.is_empty();
        let (stores, _) = self.each(
            move |me, added| Ok(signed(added).then(|| of(added, me.live(added)))),
            |added| Some(signed(added).then(|| of(added, held(added, self.signed(added).kept_live())))),
        );
        stores.into_iter().flatten().collect()
    }

    /// Give these apps of one store the stars its people gave them, where it says.
    fn rate(&self, live: &Live, apps: &mut [AppSummary]) {
        if live.ratings.is_empty() || apps.is_empty() {
            return;
        }
        let Ok(ratings) = live::ratings(self.http.as_ref(), live) else { return };
        for app in apps {
            app.rating = app.id.key.split_once('/').and_then(|(_, id)| ratings.get(id)).cloned();
        }
    }

    /// How many apps there are to use, for looking at a source before it is added.
    pub(crate) fn count(&self) -> Result<u64> {
        self.added.iter().map(|added| Ok(self.read(added)?.len() as u64)).sum()
    }

    /// The apps one source lists.
    fn read(&self, added: &Added) -> Result<Vec<App>> {
        if !added.key.is_empty() {
            return self.apps_of(self.signed(added).read(self.over(added).as_ref())?.lists);
        }
        self.plain(added, self.over(added).get(&added.url)?)
    }

    /// The apps on a list that is not signed.
    fn plain(&self, added: &Added, text: String) -> Result<Vec<App>> {
        let lists = || self.lists.lock().unwrap_or_else(|e| e.into_inner());
        let before = lists().get(&added.url).filter(|kept| kept.text == text).map(|kept| kept.is_shelf);
        let shelf = before.unwrap_or_else(|| recipe::is_shelf(&text));
        if added.plugin.is_some_and(|kind| (kind == Kind::Recipes) != shelf) {
            return Err(crate::told::Told::new("This plugin is no longer what it was when you added it.")
                .detail("Its list is of another kind now. If you still want it, remove the plugin and add it again.")
                .into());
        }
        let known = if shelf { Known::now(self.http.as_ref(), false) } else { Arc::default() };
        if let Some(kept) = lists().get(&added.url).filter(|kept| kept.text == text && kept.known == known) {
            return Ok(kept.apps.clone());
        }
        let mut apps = parsed(&text, &added.url, &known)?.apps;
        apps.retain(usable);
        lists().insert(added.url.clone(), Kept { text, is_shelf: shelf, known, apps: apps.clone() });
        Ok(apps)
    }

    /// The apps in a signed store's lists.
    fn apps_of(&self, lists: Vec<super::signed::List>) -> Result<Vec<App>> {
        let mut apps = Vec::new();
        for list in lists {
            apps.extend(parsed(&list.text, &list.address, Known::bundled())?.apps);
        }
        // (What a recipe finds is on nobody's signed list.)
        apps.retain(|app| app.recipe.is_none());
        apps.iter_mut().for_each(only_with_checksums);
        apps.retain(usable);
        Ok(apps)
    }

    fn find(&self, key: &str) -> Result<(&Added, App)> {
        let (source, id) = key
            .split_once('/')
            .ok_or_else(|| Error::NotFound(format!("\"{key}\" is not an app from one of your sources")))?;
        let added = self
            .added
            .iter()
            .find(|added| slug(&added.name) == source)
            .ok_or_else(|| Error::NotFound(format!("The source “{source}” is no longer among yours.")))?;
        let app = self.read(added)?.into_iter().find(|app| app.id == id).ok_or_else(|| self.why_gone(added, id))?;
        Ok((added, app))
    }

    /// What a recipe finds on its app's website, and whether that is only what was there
    /// before, since the website does not answer now.
    fn follow(&self, key: &str, recipe: &Recipe) -> Result<(Vec<Release>, bool)> {
        let came = super::recipes::followed_outside(recipe, self.http.as_ref());
        let silent = match &came {
            Ok((found, true)) => Some(Ok(found.clone())),
            Err(e @ Error::Network(_)) => Some(Err(e.told(recipe.name.trim()))),
            _ => None,
        };
        let mut all = self.silent.lock().unwrap_or_else(|e| e.into_inner());
        match silent {
            Some(came) => all.insert(key.to_string(), (Instant::now(), came)),
            None => all.remove(key),
        };
        came
    }

    /// Why an app is no longer to be had from a source that could be read.
    fn why_gone(&self, added: &Added, id: &str) -> Error {
        let text = match added.key.is_empty() {
            true => self.over(added).get(&added.url).unwrap_or_default(),
            false => String::new(),
        };
        // (What would be on its list if no name were taken.)
        let all = recipe::from_outside(&text, &Known::default()).map(|(recipes, _)| recipes).unwrap_or_default();
        let known = Known::now(self.http.as_ref(), false);
        match all.iter().find(|recipe| recipe.id == id).filter(|recipe| recipe.left_out(&known).is_some()) {
            Some(recipe) => crate::told::Told::new(format!(
                "Crumpet Market now has its own recipe for an app called {}.",
                recipe.name.trim()
            ))
            .detail(format!(
                "So it no longer gets this one from “{}”, and finds no newer version of it there. To have updates \
                 again, search for the app and install it from its own page. If it isn't found, update Crumpet \
                 Market first.",
                added.name
            ))
            .into(),
            None => Error::NotFound(format!("“{}” no longer lists “{id}”.", added.name)),
        }
    }

    /// Every app there is, with what it has published: for saying how many of them a
    /// device can have, before a source is added. No website a recipe names is asked for
    /// that: its files go by their names, and `None` stands for an app with one whose
    /// name only its website says.
    pub(crate) fn everything(&self) -> Result<Vec<Option<Vec<Release>>>> {
        let mut every = Vec::new();
        for added in &self.added {
            every.extend(self.read(added)?.into_iter().map(|app| match &app.recipe {
                Some(recipe) => named(recipe),
                // (One whose files can't be checked is not to be had anywhere.)
                None => Some(self.releases_of(added, app).unwrap_or_default()),
            }));
        }
        Ok(every)
    }

    /// What one app has published, newest first: its files, or where it is sold and not
    /// bought, the page to buy it at.
    fn releases_of(&self, added: &Added, app: App) -> Result<Vec<Release>> {
        let store = slug(&added.name);
        let sold = !app.price.trim().is_empty();
        let mine = sold && self.owned.read().unwrap().get(&store).is_some_and(|mine| mine.contains(&app.id));
        if sold && !mine {
            return Ok(for_sale(added, &app));
        }
        let (base, id) = (app.base, app.id);
        // The author means the file to be checked, and it could not be: it is left out,
        // not installed as if nothing had been given.
        let mut unreadable = None;
        let releases: Vec<Release> = app
            .releases
            .into_iter()
            .map(|release| Release {
                version: release.version.clone(),
                published: release.date,
                prerelease: release.prerelease,
                downloads: None,
                notes: release.notes,
                assets: release
                    .files
                    .into_iter()
                    .filter_map(|file| {
                        let url = whole(&base, &file.url).filter(|url| may_name(added, url))?;
                        // What the file is called decides what it is for, so a name
                        // can be given where the address does not end in one.
                        let from_url =
                            url.split(['?', '#']).next().unwrap_or("").rsplit('/').next().unwrap_or("").to_string();
                        let name = file.name.filter(|n| !n.trim().is_empty()).unwrap_or(from_url);
                        let Some(digest) = checksum(file.sha256.as_deref()) else {
                            unreadable.get_or_insert(name);
                            return None;
                        };
                        // One that was bought is asked for with the person's sign-in,
                        // when it is installed.
                        let url = match mine {
                            true => {
                                let (store, app) = (store.clone(), id.clone());
                                live::Bought { store, app, version: release.version.clone(), file: name.clone() }
                                    .written()
                            }
                            false => url,
                        };
                        (!name.is_empty()).then_some(Asset {
                            name,
                            size: file.size,
                            url,
                            digest,
                            info: None,
                            adds_source: None,
                            classic: false,
                        })
                    })
                    .collect(),
            })
            .collect();
        match unreadable {
            Some(file) if releases.iter().all(|release| release.assets.is_empty()) => Err(Error::Unsupported(format!(
                "The checksum its list gives for {file} is not a SHA-256, so the file can't be checked. Whoever keeps the list can correct it."
            ))),
            _ => Ok(releases),
        }
    }

    fn summary_of(added: &Added, app: &App) -> AppSummary {
        let mut summary =
            AppSummary::new(AppId::new(SourceKind::Own, format!("{}/{}", slug(&added.name), app.id)), app.name.trim());
        summary.summary = app.summary.trim().to_string();
        summary.author = if app.author.trim().is_empty() { added.name.clone() } else { app.author.trim().to_string() };
        // (A recipe is held to websites whoever's list it is on.)
        let may = |url: &str| {
            url.starts_with("https://") && (app.recipe.is_none() || recipe::on_a_website(url)) && may_name(added, url)
        };
        summary.homepage = Some(app.homepage.as_str()).filter(|h| may(h)).unwrap_or("").to_string();
        summary.license = app.license.clone();
        summary.icon_url = app.icon.as_deref().and_then(|icon| whole(&app.base, icon)).filter(|u| may(u));
        summary.version = app.releases.first().map(|r| r.version.clone());
        // Which of the person's sources it is from, for its page and its tile.
        summary.origin = Some(added.name.clone());
        summary.min_age = app.min_age;
        summary.price =
            Some(app.price.trim()).filter(|price| !price.is_empty()).map(|price| price.chars().take(40).collect());
        summary.adult = app.min_age.is_some_and(|age| age >= 18);
        let known = crate::categories::ALL.iter().map(|category| category.key);
        summary.categories = known.filter(|key| app.categories.iter().any(|given| given == key)).collect();
        // The only websites its recipe may ask, for its page to say.
        let hosts = app.recipe.iter().flat_map(|recipe| &recipe.hosts);
        summary.links.extend(hosts.map(|host| ("host", host.trim().to_string()))); // (not shown)
        for (kind, url) in [
            ("bugs", &app.links.bugs),     // (not shown)
            ("donate", &app.links.donate), // (not shown)
            ("source", &app.links.source), // (not shown)
            ("help", &app.links.help),     // (not shown)
        ] {
            if may(url) && valid_address(url) {
                summary.links.push((kind, url.clone()));
            }
        }
        summary
    }

    /// The same without the sources that are switched off: for searches and lists.
    fn on(&self) -> OwnSources {
        let added = self.added.iter().filter(|added| !added.off).cloned().collect();
        OwnSources { added, ..self.clone() }
    }

    /// Ask something of every source at once, each for itself, so that one that stalls
    /// does not keep the others' answers: it is gone on without after a while, and what
    /// comes of it is there the next time. The answers in the sources' order, and why the
    /// last one that has none could not be read. `late`: what to go by meanwhile.
    fn each<T: Send + 'static>(
        &self,
        ask: impl Fn(&OwnSources, &Added) -> Result<T> + Send + Sync + 'static,
        late: impl Fn(&Added) -> Option<T>,
    ) -> (Vec<T>, Option<Error>) {
        let ask = Arc::new(ask);
        let (say, answers) = std::sync::mpsc::channel();
        for (n, added) in self.added.iter().cloned().enumerate() {
            let (me, ask, say) = (self.clone(), ask.clone(), say.clone());
            std::thread::spawn(move || {
                let _ = say.send((n, ask(&me, &added)));
            });
        }
        drop(say);
        let until = Instant::now() + WAIT_FOR_ALL;
        let mut found: Vec<Option<Result<T>>> = self.added.iter().map(|_| None).collect();
        while let Ok((n, answer)) = answers.recv_timeout(until.saturating_duration_since(Instant::now())) {
            found[n] = Some(answer);
        }
        let mut failed = None;
        let mut told = Vec::new();
        for (added, answer) in self.added.iter().zip(found) {
            let slow = || Error::Network(format!("{} takes too long to answer. Try again later.", added.name));
            match answer.unwrap_or_else(|| late(added).ok_or_else(slow)) {
                Ok(answer) => told.push(answer),
                Err(e) => failed = Some(Error::Network(format!("“{}” could not be read: {e}", added.name))),
            }
        }
        (told, failed)
    }

    /// The apps of one source as they are kept, without asking anybody.
    fn read_kept(&self, added: &Added) -> Option<Vec<App>> {
        if !added.key.is_empty() {
            return self.apps_of(self.signed(added).kept()?.lists).ok();
        }
        self.plain(added, self.over(added).kept(&added.url)?).ok()
    }

    /// Those of these apps that have every word in what is said of them.
    fn with_words(added: &Added, apps: &[App], words: &[String]) -> Vec<AppSummary> {
        let has_all = |app: &&App| {
            let text = format!("{} {} {} {}", app.name, app.id, app.summary, app.author).to_lowercase();
            !words.is_empty() && words.iter().all(|word| text.contains(word.as_str()))
        };
        apps.iter().filter(has_all).map(|app| Self::summary_of(added, app)).collect()
    }

    /// One source's answer to a search, and of how many it named: some may not be usable.
    fn found_in(&self, added: &Added, query: &str, words: &[String], limit: usize) -> Result<(Vec<AppSummary>, usize)> {
        let apps = self.read(added)?;
        // The store's own search knows more than the words in its lists. It says
        // which apps, and what they are is still read from what it signed.
        let live = self.live(added);
        let asked = !live.search.is_empty() && !words.is_empty();
        let theirs = asked.then(|| live::search(self.http.as_ref(), &live, query, limit).ok()).flatten();
        let named = theirs.as_ref().map_or(0, Vec::len);
        let mut hits: Vec<AppSummary> = match theirs {
            Some(ids) => {
                let found = ids.iter().filter_map(|id| apps.iter().find(|app| app.id == *id));
                found.map(|app| Self::summary_of(added, app)).collect()
            }
            None => Self::with_words(added, &apps, words),
        };
        self.rate(&live, &mut hits);
        let named = named.max(hits.len());
        Ok((hits, named))
    }
}

impl Source for OwnSources {
    fn kind(&self) -> SourceKind {
        SourceKind::Own
    }

    fn available_on(&self, _platform: &Platform) -> bool {
        !self.added.is_empty()
    }

    fn search(&self, query: &str, limit: usize) -> Result<Vec<AppSummary>> {
        self.search_in_full(query, limit).map(|(hits, _)| hits)
    }

    /// (Not in full where one of them is down and nothing of it is kept, though the others
    /// answered, or where there may be more than was asked for.)
    fn search_in_full(&self, query: &str, limit: usize) -> Result<(Vec<AppSummary>, bool)> {
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        let limit = limit.max(1);
        let (theirs, wanted) = (query.to_string(), words.clone());
        let (found, failed) = self.on().each(
            move |me, added| me.found_in(added, &theirs, &wanted, limit),
            |added| {
                let hits = Self::with_words(added, &self.read_kept(added)?, &words);
                let named = hits.len();
                Some((hits, named))
            },
        );
        let all = found.iter().map(|(_, named)| named).sum::<usize>() < limit;
        let mut hits: Vec<AppSummary> = found.into_iter().flat_map(|(hits, _)| hits).collect();
        hits.truncate(limit);
        // One source being down does not hide what the others have.
        match (hits.is_empty(), failed) {
            (true, Some(e)) => Err(e),
            (_, failed) => Ok((hits, all && failed.is_none())),
        }
    }

    fn summary(&self, key: &str) -> Result<AppSummary> {
        let (added, app) = self.find(key)?;
        let mut summary = Self::summary_of(added, &app);
        self.rate(&self.live(added), std::slice::from_mut(&mut summary));
        Ok(summary)
    }

    fn releases(&self, key: &str) -> Result<Vec<Release>> {
        let (added, app) = self.find(key)?;
        match &app.recipe {
            Some(recipe) => {
                // (Once: whoever tries again wants it asked again.)
                let silent = self.silent.lock().unwrap_or_else(|e| e.into_inner()).remove(key);
                match silent.filter(|(at, _)| at.elapsed() < SILENT_FOR) {
                    Some((_, came)) => Ok(came?),
                    None => super::recipes::followed_outside(recipe, self.http.as_ref()).map(|(found, _)| found),
                }
            }
            None => self.releases_of(added, app),
        }
    }

    /// A store or list that fails, or is refused, is read as it last was: true of the
    /// past, and no word on whether there is anything newer.
    fn up_to_date(&self, key: &str) -> Result<()> {
        let (source, id) = key.split_once('/').unwrap_or((key, ""));
        let Some(added) = self.added.iter().find(|added| slug(&added.name) == source) else { return Ok(()) };
        if added.key.is_empty() {
            let old = || Error::Network(format!("“{}” could not be read just now.", added.name));
            let failed = || self.failed.lock().unwrap_or_else(|e| e.into_inner());
            if failed().get(&added.url).is_some_and(|at| at.elapsed() < Duration::from_secs(60)) {
                return Err(old());
            }
            let http = self.over(added);
            let read = http.get(&added.url).map(|_| http.stale(&added.url));
            // (Whether to ask over an open connection is a question to the person, no failure.)
            if !matches!(read, Ok(false) | Err(Error::PlainHttp { .. })) {
                failed().insert(added.url.clone(), Instant::now());
            }
            if read? {
                return Err(old());
            }
            // The list says how to look, and the app's own website what there is.
            let app = self.read(added)?.into_iter().find(|app| app.id == id);
            let Some(recipe) = app.and_then(|app| app.recipe) else { return Ok(()) };
            return match self.follow(key, &recipe)?.1 {
                true => Err(Error::Network(format!("{}'s website could not be read just now.", recipe.name.trim()))),
                false => Ok(()),
            };
        }
        match self.signed(added).read(self.over(added).as_ref())?.old {
            Some(why) => Err(Error::Network(why)),
            None => Ok(()),
        }
    }

    fn about(&self, key: &str) -> Result<Option<String>> {
        Ok(self.find(key)?.1.description.filter(|text| !text.trim().is_empty()))
    }

    fn reviews_in(&self, key: &str, language: &str) -> Vec<crate::ratings::Review> {
        self.reviews_after(key, language, "").0
    }

    fn reviews(&self, key: &str) -> Vec<crate::ratings::Review> {
        self.reviews_in(key, "en")
    }

    fn reviews_after(&self, key: &str, language: &str, mark: &str) -> (Vec<crate::ratings::Review>, String) {
        let Some((store, app)) = key.split_once('/') else { return Default::default() };
        let Some(added) = self.added.iter().find(|added| slug(&added.name) == store) else { return Default::default() };
        let live = self.live(added);
        match live.reviews.is_empty() {
            true => Default::default(),
            false => live::reviews(self.http.as_ref(), &live, app, language, mark).unwrap_or_default(),
        }
    }

    fn pictures(&self, key: &str) -> Vec<String> {
        let Ok((added, app)) = self.find(key) else { return Vec::new() };
        let shots = app.screenshots.iter().take(12).filter_map(|shot| whole(&app.base, shot));
        shots.filter(|url| url.starts_with("https://") && may_name(added, url)).collect()
    }

    /// Each source is a row on the home page, under its own name.
    fn collections(&self, limit: usize) -> Vec<(String, Vec<AppSummary>)> {
        let row = move |added: &Added, apps: &[App]| -> Vec<AppSummary> {
            apps.iter().take(limit).map(|app| Self::summary_of(added, app)).collect()
        };
        let (rows, _) = self.on().each(
            move |me, added| {
                let mut apps = row(added, &me.read(added)?);
                me.rate(&me.live(added), &mut apps);
                Ok((added.name.clone(), apps))
            },
            |added| Some((added.name.clone(), row(added, &self.read_kept(added)?))),
        );
        rows.into_iter().filter(|(_, apps)| !apps.is_empty()).collect()
    }

    fn origins(&self) -> Vec<String> {
        self.added.iter().filter(|added| !added.off).map(|added| added.name.clone()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// A made-up server: each address answers with what the test gave it.
    struct Web(HashMap<&'static str, &'static str>);
    impl Http for Web {
        fn get(&self, url: &str) -> Result<String> {
            self.0.get(url).map(|body| body.to_string()).ok_or_else(|| Error::NotFound(url.to_string()))
        }
        fn download(
            &self,
            _: &str,
            _: &std::path::Path,
            _: &mut dyn FnMut(u64, Option<u64>) -> bool,
        ) -> Result<String> {
            unreachable!()
        }
    }

    const LIST: &str = r#"{
        "name": "Workshop apps",
        "apps": [
          { "id": "gauge", "name": "Gauge", "summary": "Reads the workshop's sensors", "author": "Workshop",
            "icon": "icons/gauge.png", "description": "Longer words about Gauge.",
            "releases": [
              { "version": "2.1.0", "date": "2026-11-01", "notes": "Faster.",
                "files": [
                  { "url": "gauge-2.1.0-x86_64.AppImage", "sha256": "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA", "size": 100 },
                  { "url": "/files/gauge-2.1.0-setup.exe" },
                  { "url": "https://cdn.example.net/gauge-2.1.0.dmg" },
                  { "url": "ftp://old.example/gauge.zip" },
                  { "url": "https://dl.example.org/get?id=7", "name": "gauge_2.1.0_amd64.deb" }
                ] },
              { "version": "2.0.0", "files": [ { "url": "gauge-2.0.0-x86_64.AppImage" } ] }
            ] },
          { "id": "../escape", "name": "Bad id", "releases": [ { "version": "1", "files": [ { "url": "x.zip" } ] } ] },
          { "id": "empty", "name": "No files", "releases": [ { "version": "1", "files": [] } ] }
        ] }"#;
    const AT: &str = "https://example.org/apps/index.json";

    fn sources() -> OwnSources {
        let web = Web(HashMap::from([(AT, LIST)]));
        OwnSources::new(
            Arc::new(web),
            vec![Added { name: "Workshop apps".into(), url: AT.into(), ..Default::default() }],
        )
    }

    #[test]
    fn a_list_switched_off_is_left_out_but_its_apps_still_open() {
        let web = Web(HashMap::from([(AT, LIST)]));
        let off = Added { name: "Workshop apps".into(), url: AT.into(), off: true, ..Default::default() };
        let own = OwnSources::new(Arc::new(web), vec![off]);
        assert!(own.search("sensors", 10).unwrap().is_empty());
        assert!(own.collections(10).is_empty() && own.origins().is_empty());
        assert_eq!(own.summary("workshop-apps/gauge").unwrap().name, "Gauge");
        assert_eq!(own.versions(&["workshop-apps/gauge".to_string()]).len(), 1, "what is installed keeps its updates");
        assert!(own.up_to_date("workshop-apps/gauge").is_ok());
        assert!(OwnSources::new(Arc::new(Web(HashMap::new())), own.added).up_to_date("workshop-apps/gauge").is_err());
    }

    fn shared(kind: Kind, text: &'static str) -> OwnSources {
        let added = Added { name: "Tools".into(), url: AT.into(), plugin: Some(kind), ..Default::default() };
        // (What answers at GitHub's own address is never to be read for a recipe.)
        let web = HashMap::from([(AT, text), ("https://api.github.com/user", "https://gauge.example/x.dmg")]);
        OwnSources::new(Arc::new(Web(web)), vec![added])
    }

    const RECIPES: &str = r#"{ "recipes": [ { "id": "gauge", "name": "Gauge", "homepage": "https://api.github.com/x",
        "icon": "https://api.github.com/i.png", "hosts": ["gauge.example", "github.com"], "version": "2.0",
        "files": [ { "url": "https://gauge.example/gauge-{version}.zip" },
                   { "url": "https://api.github.com/repos/a/b/releases/assets/1", "name": "gauge.exe" },
                   { "url": { "page": "https://api.github.com/user", "find": "(.+)" }, "name": "gauge.dmg" } ] } ] }"#;

    #[test]
    fn a_plugin_stays_the_kind_it_was_added_as() {
        let apps = r#"{"apps":[{"id":"gauge","name":"Gauge","releases":[{"version":"1","files":[{"url":"g.zip"}]}]}]}"#;
        assert_eq!(shared(Kind::Source, apps).search("gauge", 5).unwrap().len(), 1);
        assert_eq!(shared(Kind::Recipes, RECIPES).search("gauge", 5).unwrap().len(), 1);
        for other in [shared(Kind::Recipes, apps), shared(Kind::Source, RECIPES)] {
            let said = other.summary("tools/gauge").unwrap_err().told("").summary;
            assert_eq!(said, "This plugin is no longer what it was when you added it.");
            assert!(other.search("gauge", 5).is_err());
        }
    }

    #[test]
    fn what_a_plugin_names_is_on_a_website() {
        const LISTED: &str = r#"{"apps":[{"id":"gauge","name":"Gauge","homepage":"https://192.168.1.1/",
            "icon":"https://nas.lan/i.png","screenshots":["https://10.0.0.1/a.png","https://a.example/b.png"],
            "links":{"help":"https://router.home.arpa/"},
            "releases":[{"version":"1","files":[{"url":"http://192.168.1.1/apply?x=1","name":"a.zip"},
            {"url":"https://api.github.com/x","name":"b.zip"},{"url":"c.zip"}]}]}]}"#;
        let files = |own: &OwnSources| -> Vec<String> {
            let releases = own.releases("tools/gauge").unwrap();
            releases.into_iter().flat_map(|release| release.assets).map(|file| file.url).collect()
        };
        let plugin = shared(Kind::Source, LISTED);
        assert_eq!(files(&plugin), ["https://example.org/apps/c.zip"]);
        assert_eq!(plugin.pictures("tools/gauge"), ["https://a.example/b.png"]);
        let page = plugin.summary("tools/gauge").unwrap();
        assert_eq!((page.homepage.as_str(), page.icon_url, page.links.len()), ("", None, 0));
        // One the person gave the address of may well be of something at home.
        let mut mine = shared(Kind::Source, LISTED);
        mine.added[0].plugin = None;
        assert_eq!(files(&mine).len(), 3);
        assert_eq!(mine.summary("tools/gauge").unwrap().homepage, "https://192.168.1.1/");

        // A recipe is held to it on whichever list it is, and asks nothing anywhere else.
        for kind in [Some(Kind::Recipes), None] {
            let mut recipes = shared(Kind::Recipes, RECIPES);
            recipes.added[0].plugin = kind;
            assert_eq!(files(&recipes), ["https://gauge.example/gauge-2.0.zip"]);
            let page = recipes.summary("tools/gauge").unwrap();
            assert_eq!((page.homepage.as_str(), page.icon_url), ("", None));
        }
    }

    /// What a recipe finds is on nobody's signed list.
    #[test]
    fn a_signed_store_has_no_recipes() {
        let lists = || vec![super::super::signed::List { address: AT.into(), text: RECIPES.into() }];
        assert!(shared(Kind::Source, RECIPES).apps_of(lists()).unwrap().is_empty());
        assert!(problems(RECIPES, AT, true).iter().any(|line| line.contains("a signed store can't have recipes")));
        assert!(problems(RECIPES, AT, false).is_empty());
    }

    /// An app that got a shared recipe since this version was made: known from the list
    /// that is kept, and asked for where a list is looked at.
    #[test]
    fn the_shared_recipes_there_are_now_count() {
        struct Shares(&'static str);
        impl Http for Shares {
            fn get(&self, url: &str) -> Result<String> {
                Ok(if url == AT { RECIPES } else { self.0 }.to_string())
            }
            fn kept(&self, url: &str) -> Option<String> {
                (url == recipe::SHARED).then(|| self.0.to_string())
            }
            fn download(
                &self,
                _: &str,
                _: &std::path::Path,
                _: &mut dyn FnMut(u64, Option<u64>) -> bool,
            ) -> Result<String> {
                unreachable!()
            }
        }
        let theirs = r#"{ "format": 2, "recipes": [ { "id": "gauge-pro", "name": "GAUGE", "homepage": "https://g.example/",
            "hosts": ["g.example"], "version": "1", "files": [ { "url": "https://g.example/g.zip" } ] } ] }"#;
        let own = |list| OwnSources::new(Arc::new(Shares(list)), shared(Kind::Recipes, RECIPES).added);
        assert_eq!(own(r#"{ "recipes": [] }"#).search("gauge", 5).unwrap().len(), 1);
        assert!(own(theirs).search("gauge", 5).unwrap().is_empty());
        let none = look(&Shares(theirs), AT).unwrap_err().told("").summary;
        assert_eq!(none, "None of the recipes on this list can be used.");
        assert_eq!(recipes_at(&Shares(theirs), AT).unwrap().left_out, [("Gauge".into(), recipe::LeftOut::FalseName)]);
        // Somebody who has it from there is told why nothing newer comes.
        let gone = |list, app| own(list).summary(app).unwrap_err().told("");
        let told = gone(theirs, "tools/gauge");
        assert_eq!(told.summary, "Crumpet Market now has its own recipe for an app called Gauge.");
        assert!(told.detail.contains("“Tools”"));
        assert!(!gone(theirs, "tools/other").summary.contains("recipe"));
        // The name is taken as well by one that only a newer version can use.
        let newer = theirs.replace("\"id\"", "\"fetch\": \">=99.0.0\", \"id\"");
        assert!(own(Box::leak(newer.into_boxed_str())).search("gauge", 5).unwrap().is_empty());
    }

    /// A website that does not answer has not said that there is nothing newer.
    #[test]
    fn an_old_answer_of_an_apps_website_is_not_up_to_date() {
        use crate::http::CachedHttp;
        struct Site(Arc<std::sync::atomic::AtomicBool>, Arc<Mutex<u32>>);
        impl Http for Site {
            fn get(&self, url: &str) -> Result<String> {
                *self.1.lock().unwrap() += u32::from(url != AT);
                match url {
                    AT => Ok(r#"{ "recipes": [ { "id": "gauge", "name": "Gauge", "homepage": "https://g.example/",
                        "hosts": ["g.example"], "version": { "page": "https://g.example/", "find": "v([0-9.]+)" },
                        "files": [ { "url": "https://g.example/g-{version}.zip" } ] } ] }"#
                        .into()),
                    "https://g.example/" if !self.0.load(std::sync::atomic::Ordering::SeqCst) => Ok("v2.0".into()),
                    _ => Err(Error::Network("offline".into())),
                }
            }
            fn download(
                &self,
                _: &str,
                _: &std::path::Path,
                _: &mut dyn FnMut(u64, Option<u64>) -> bool,
            ) -> Result<String> {
                unreachable!()
            }
        }
        let dir = std::env::temp_dir().join(format!("crumpet-fetch-old-site-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let asked = Arc::new(Mutex::new(0));
        let down = Arc::new(std::sync::atomic::AtomicBool::default());
        let web = Arc::new(CachedHttp::new(Site(down.clone(), asked.clone()), dir.clone(), Duration::from_secs(3600)));
        let own = OwnSources::new(web, shared(Kind::Recipes, RECIPES).added);
        let version = || own.releases("tools/gauge").unwrap()[0].version.clone();
        assert_eq!(version(), "2.0");
        assert!(own.up_to_date("tools/gauge").is_ok());
        let two_hours_ago = std::time::SystemTime::now() - Duration::from_secs(7200);
        for file in std::fs::read_dir(&dir).unwrap().flatten() {
            let file = std::fs::File::options().write(true).open(file.path()).unwrap();
            file.set_modified(two_hours_ago).unwrap();
        }
        down.store(true, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(version(), "2.0", "what was found before is still shown");
        let said = own.up_to_date("tools/gauge").unwrap_err().to_string();
        assert!(said.contains("Gauge's website"), "{said}");
        assert_eq!((*asked.lock().unwrap(), version()), (3, "2.0".into()));
        assert_eq!(*asked.lock().unwrap(), 3, "not asked again within one check");
        assert_eq!((version(), *asked.lock().unwrap()), ("2.0".into(), 4), "but by whoever tries again");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// What a store somebody shared answers itself is held to websites as its lists are.
    #[test]
    fn a_shared_store_sends_nobody_home() {
        let live: Live = serde_json::from_value(serde_json::json!({
            "search": "https://api.github.com/search/repositories", "ratings": "https://192.168.1.1/x",
            "reviews": "https://nas.lan/r", "owned": "https://shop.example/o", "files": "https://10.0.0.1/f",
            "sign_in": { "device": "https://shop.example/d", "token": "https://router.home.arpa/t", "client_id": "c" }
        }))
        .unwrap();
        let mut added = Added { name: "Tools".into(), url: AT.into(), ..Default::default() };
        assert_eq!(held(&added, live.clone()), live, "one the person gave the address of may be at home");
        added.plugin = Some(Kind::Source);
        let left = Live { owned: "https://shop.example/o".into(), shared: true, ..Default::default() };
        assert_eq!(held(&added, live), left);
        // What it answers sends nobody there either, and is not read from where it leads.
        struct Leads;
        impl Http for Leads {
            fn get(&self, _: &str) -> Result<String> {
                Ok(r#"{"apps":["gauge"],"reviews":[{"stars":5,"link":"https://192.168.1.1/x"}]}"#.into())
            }
            fn get_landed(&self, url: &str) -> Result<(String, String)> {
                Ok((self.get(url)?, url.replace("https://away.example/", "https://192.168.1.1/")))
            }
            fn get_signed(&self, _: &str, _: &str) -> Result<String> {
                Ok(r#"{"url":"https://192.168.1.1/x"}"#.into())
            }
            fn download(
                &self,
                _: &str,
                _: &std::path::Path,
                _: &mut dyn FnMut(u64, Option<u64>) -> bool,
            ) -> Result<String> {
                unreachable!()
            }
        }
        let bought = live::Bought { store: "tools".into(), app: "g".into(), version: "1".into(), file: "g.zip".into() };
        for shared in [true, false] {
            let at = |host: &str| Live {
                search: format!("https://{host}/s"),
                ratings: format!("https://{host}/a"),
                reviews: format!("https://{host}/r"),
                files: format!("https://{host}/f"),
                shared,
                ..Default::default()
            };
            assert_eq!(live::search(&Leads, &at("away.example"), "g", 5).is_err(), shared);
            assert_eq!(live::reviews(&Leads, &at("away.example"), "g", "en", "").is_err(), shared);
            let (reviews, _) = live::reviews(&Leads, &at("shop.example"), "g", "en", "").unwrap();
            assert_eq!(reviews[0].link.is_empty(), shared);
            assert_eq!(live::file_address(&Leads, &at("shop.example"), "key", &bought).is_err(), shared);
        }
        // Nor the page to buy an app at.
        const SOLD: &str = r#"{"apps":[{"id":"gauge","name":"Gauge","price":"€5","buy":"https://192.168.1.1/apply?x=1",
            "releases":[{"version":"1","files":[{"url":"g.dmg"}]}]}]}"#;
        assert!(shared(Kind::Source, SOLD).releases("tools/gauge").unwrap().is_empty());
        let mine = OwnSources::new(Arc::new(Web(HashMap::from([(AT, SOLD)]))), vec![Added { plugin: None, ..added }]);
        assert_eq!(mine.releases("tools/gauge").unwrap()[0].assets.len(), 1);
    }

    /// A list is read again as soon as it says something else, and is not before.
    #[test]
    fn a_long_list_is_read_once() {
        let many: Vec<String> = (0..300)
            .map(|n| {
                RECIPES.split_once("[ ").unwrap().1.rsplit_once(" ] }").unwrap().0.replacen(
                    "\"gauge\"",
                    &format!("\"g{n}\""),
                    1,
                )
            })
            .collect();
        let text: &'static str = Box::leak(format!(r#"{{ "recipes": [ {} ] }}"#, many.join(",")).into_boxed_str());
        let own = shared(Kind::Recipes, text);
        let timed = |own: &OwnSources| {
            let began = Instant::now();
            assert_eq!(own.search("gauge", 500).unwrap().len(), 300);
            began.elapsed()
        };
        let first = timed(&own);
        let again = (0..5).map(|_| timed(&own)).min().unwrap();
        assert!(again * 3 < first, "{first:?}, then {again:?}");
        let other = OwnSources { http: shared(Kind::Recipes, RECIPES).http, ..own };
        assert_eq!(other.search("gauge", 500).unwrap().len(), 1);
    }

    #[test]
    fn too_many_recipes_are_refused_with_the_reason() {
        let text = format!(r#"{{ "recipes": [{}] }}"#, vec!["{}"; recipe::MOST + 1].join(","));
        let own = shared(Kind::Recipes, Box::leak(text.into_boxed_str()));
        assert_eq!(own.summary("tools/x").unwrap_err().told("").summary, "This list has too many recipes.");
    }

    #[test]
    fn one_store_that_is_down_is_told_though_the_others_answer() {
        let mut own = sources();
        assert!(own.search_in_full("sensors", 10).unwrap().1);
        assert!(!own.search_in_full("sensors", 1).unwrap().1, "there may be more");
        own.added.push(Added {
            name: "Down".into(),
            url: "https://down.example/i.json".into(),
            key: String::new(),
            ..Default::default()
        });
        let (hits, in_full) = own.search_in_full("sensors", 10).unwrap();
        assert_eq!((hits.len(), in_full), (1, false));
        assert!(own.search_in_full("nowhere", 10).is_err());
    }

    #[test]
    fn a_list_on_the_persons_own_server_is_a_source_of_apps() {
        let own = sources();
        assert_eq!(
            look(own.http.as_ref(), AT).unwrap(),
            ("Workshop apps".to_string(), 1),
            "only the usable app counts"
        );
        let hits = own.search("sensors", 10).unwrap();
        assert_eq!(hits.len(), 1);
        let app = &hits[0];
        assert_eq!(app.id.to_string(), "own:workshop-apps/gauge");
        assert_eq!(
            (app.name.as_str(), app.author.as_str(), app.origin.as_deref()),
            ("Gauge", "Workshop", Some("Workshop apps"))
        );
        assert_eq!(app.icon_url.as_deref(), Some("https://example.org/apps/icons/gauge.png"), "beside the list");
        assert_eq!(app.version.as_deref(), Some("2.1.0"));
        assert!(own.search("escape", 10).unwrap().is_empty() && own.search("files", 10).unwrap().is_empty());
        assert_eq!(own.about("workshop-apps/gauge").unwrap().as_deref(), Some("Longer words about Gauge."));

        // Its files: addresses made whole, checksums kept, anything but http left out.
        let releases = own.releases("workshop-apps/gauge").unwrap();
        assert_eq!(releases.len(), 2);
        let files: Vec<(&str, &str)> = releases[0].assets.iter().map(|a| (a.name.as_str(), a.url.as_str())).collect();
        assert_eq!(
            files,
            [
                ("gauge-2.1.0-x86_64.AppImage", "https://example.org/apps/gauge-2.1.0-x86_64.AppImage"),
                ("gauge-2.1.0-setup.exe", "https://example.org/files/gauge-2.1.0-setup.exe"),
                ("gauge-2.1.0.dmg", "https://cdn.example.net/gauge-2.1.0.dmg"),
                ("gauge_2.1.0_amd64.deb", "https://dl.example.org/get?id=7"),
            ]
        );
        assert_eq!(releases[0].assets[0].digest.as_deref(), Some(format!("sha256:{}", "a".repeat(64)).as_str()));
        assert!(releases[0].assets[1].digest.is_none());
        // And a row on the home page under its own name.
        let rows = own.collections(10);
        assert_eq!((rows[0].0.as_str(), rows[0].1.len()), ("Workshop apps", 1));
    }

    #[test]
    fn a_checksum_that_cannot_be_read_leaves_its_file_out() {
        let sum = "a".repeat(64);
        let list = format!(
            r#"{{"name":"Mine","apps":[
              {{"id":"one","name":"One","releases":[{{"version":"1","files":[
                {{"url":"one-1-x86_64.AppImage","sha256":"{}"}},
                {{"url":"one-1-setup.exe","sha256":"SHA256:{sum}"}},
                {{"url":"one-1.dmg","sha256":""}}]}}]}},
              {{"id":"two","name":"Two","releases":[{{"version":"1","files":[{{"url":"two.AppImage","sha256":"abc"}}]}}]}}]}}"#,
            &sum[1..]
        );
        let web = Web(HashMap::from([(AT, &*Box::leak(list.into_boxed_str()))]));
        let own =
            OwnSources::new(Arc::new(web), vec![Added { name: "Mine".into(), url: AT.into(), ..Default::default() }]);
        let files: Vec<(String, Option<String>)> =
            own.releases("mine/one").unwrap().remove(0).assets.into_iter().map(|a| (a.name, a.digest)).collect();
        assert_eq!(files, [("one-1-setup.exe".into(), Some(format!("sha256:{sum}"))), ("one-1.dmg".into(), None)]);
        // And one that comes over plain http with nothing to check it by is known as such.
        let mut asset = own.releases("mine/one").unwrap().remove(0).assets.remove(0);
        assert!(!asset.may_be_changed_on_the_way());
        asset.url = "http://nas.local/one-1-setup.exe".into();
        assert!(!asset.may_be_changed_on_the_way(), "it is checked");
        asset.digest = None;
        assert!(asset.may_be_changed_on_the_way());
        // Where that was all there is, the reason is said.
        let why = own.releases("mine/two").unwrap_err().to_string();
        assert!(why.contains("two.AppImage") && why.contains("SHA-256"), "{why}");
    }

    #[test]
    fn a_second_source_by_one_name_gets_a_short_name_of_its_own() {
        assert_eq!(free_name("Mine", &["Other"]), "Mine");
        assert_eq!(free_name("Mine", &["mine", "Mine 2"]), "Mine 3");
        // Also where the names go on past what a short name has room for.
        let long = "The Workshop's very long list of useful things, nightly";
        let mut have: Vec<String> = Vec::new();
        for _ in 0..120 {
            let taken: Vec<&str> = have.iter().map(String::as_str).collect();
            let next = free_name(long, &taken);
            assert!(have.iter().all(|one| slug(one) != slug(&next)), "{next}");
            have.push(next);
        }
        assert_eq!(free_name("数据", &["数据"]), "数据 2");
    }

    #[test]
    fn what_is_not_such_a_list_is_refused_with_the_reason() {
        let web = Web(HashMap::from([
            ("https://example.org/page.html", "<html>not json</html>"),
            ("https://example.org/empty.json", r#"{"name":"Empty","apps":[]}"#),
        ]));
        assert!(look(&web, "ftp://example.org/x").unwrap_err().to_string().contains("not a web address"));
        assert!(valid_address("http://192.168.1.20/apps.json") && valid_address("http://example.org/apps.json"));
        assert!(look(&web, "https://user@example.org/x").is_err());
        assert!(look(&web, "https://example.org/page.html").unwrap_err().to_string().contains("did not give a list"));
        assert!(look(&web, "https://example.org/empty.json").unwrap_err().to_string().contains("lists no apps"));
        assert!(look(&web, "https://example.org/gone.json").is_err());
        // A source that has gone away does not break the others, and says so when alone.
        let gone = OwnSources::new(
            Arc::new(web),
            vec![Added { name: "Gone".into(), url: "https://example.org/gone.json".into(), ..Default::default() }],
        );
        assert!(gone.search("anything", 5).unwrap_err().to_string().contains("could not be read"));
        assert!(gone.collections(5).is_empty());
        assert_eq!(slug("My Apps & Tools!"), "my-apps-tools");
        assert_eq!(slug("***"), "source");
    }
}
