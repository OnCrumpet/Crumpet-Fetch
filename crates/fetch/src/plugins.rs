//! Community plugins: what other people made for Crumpet Market and shared on GitHub.
//!
//! There is no server and no account of ours in this. Somebody puts a small
//! `crumpet-plugin.json` in a public GitHub repository and files it under the topic
//! `crumpet-plugin`; a client that opens its list of them asks GitHub for that topic and
//! reads each project's file. What the file may say is in `docs/PLUGINS.md`.
//!
//! **A plugin is data, never a program.** There are three kinds. Two are added exactly as
//! an address the person pasted (`crate::stores`):
//!
//! * a source: the address of a list of apps, a signed Crumpet store, a Flatpak store or
//!   an F-Droid repository;
//! * recipes: a list of them, each saying how to find an app on its maker's website. No
//!   one of ours has read these, so they are held to more than the shared ones
//!   (`crate::recipe::from_outside`), and their apps are kept apart from the shared ones'.
//!
//! The third is a theme: colours, which stand in the plugin's own file. One that is hard to
//! read is hidden (`crate::themes`). The client keeps the colours of the one it uses.
//!
//! A kind this version does not know is hidden with that as the reason, never guessed at.
//! (Torrent search plugins do run code. They are no part of this, and are never listed.)
//!
//! Nobody checks what is listed, and the list does not pretend otherwise: who made a
//! plugin is their GitHub name and never what its file claims, and one that calls itself
//! by the name of a source everybody knows is hidden. Those reported and found to be
//! harmful are on a public list ([`REPORTED`]), and are hidden with the reason given.
//!
//! # For a client
//!
//! 1. `Catalog::community_plugins()` when the person opens the list, not before.
//! 2. `Catalog::look_at_plugin(&plugin, &have)` when they open one: what it would add,
//!    how much of it is for this device, and what to know first. Nothing is added yet.
//!    (A theme is all there already: `plugins::look_at_theme`.)
//! 3. If they agree, `Look::offer` is accepted like any other store's.

use crate::error::{Error, Result};
use crate::http::{url_encode, Http};
use crate::model::{days_since, SourceKind};
use crate::platform::{Os, Platform};
use crate::published;
use crate::recipe::LeftOut;
use crate::safety::{self, About, Fact, Mark};
use crate::source::own;
use crate::stores::{in_a_line as line, looks, Accepted, Offer, ABOUT, NAME};
use crate::themes::{Refused, Theme};
use crate::told::Told;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::Arc;

/// The topic a repository is filed under to be found.
pub const TOPIC: &str = "crumpet-plugin";
/// The file that says what the plugin is, at the top of the repository.
pub const FILE: &str = "crumpet-plugin.json";
/// The version of that file this reads.
pub const FORMAT: u32 = 1;
/// The plugins that were reported and found harmful, or are not what they say.
pub const REPORTED: &str =
    "https://raw.githubusercontent.com/OnCrumpet/Crumpet-Fetch-Recipes/published/reported-plugins.json";
/// How somebody makes one, for a client to open.
pub const HOW_TO: &str = "https://github.com/OnCrumpet/Crumpet-Fetch/blob/main/docs/PLUGINS.md";

const RAW: &str = "https://raw.githubusercontent.com/";
/// How many are asked for: one page of GitHub's search, the lately changed ones first.
const AT_MOST: usize = 100;
/// How many of their files are read at once.
const AT_ONCE: usize = 8;
/// One that has been on GitHub for less than this many days is said to be new there.
const NEW_FOR: i64 = 30;

/// What a plugin adds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Somewhere apps come from.
    Source,
    /// How to find apps on their makers' websites.
    Recipes,
    /// Other colours for the client.
    Theme,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Source => "Source",
            Kind::Recipes => "Recipes",
            Kind::Theme => "Theme",
        }
    }

    /// The word a plugin's file has for it, which a client keeps with what was added
    /// (see `own::Added::plugin`).
    pub fn word(self) -> &'static str {
        match self {
            Kind::Source => "source",   // (not shown)
            Kind::Recipes => "recipes", // (not shown)
            Kind::Theme => "theme",     // (not shown)
        }
    }

    pub fn of(word: &str) -> Option<Kind> {
        match word {
            "source" => Some(Kind::Source),   // (not shown)
            "recipes" => Some(Kind::Recipes), // (not shown)
            "theme" => Some(Kind::Theme),     // (not shown)
            _ => None,
        }
    }
}

/// `crumpet-plugin.json`, as its author wrote it.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct File {
    format: u32,
    #[serde(rename = "type")]
    kind: String,
    name: String,
    summary: String,
    /// The address of what it adds, or where that is in the same repository.
    source: String,
    /// The fingerprint of the key a signed store has to have.
    key: String,
    /// The systems there is something for. None said: any.
    systems: Vec<String>,
}

/// A plugin that can be looked at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plugin {
    /// Its repository: `owner/name`.
    pub id: String,
    pub kind: Kind,
    pub name: String,
    pub about: String,
    /// Whose repository it is, by their GitHub name.
    pub by: String,
    /// Its page on GitHub.
    pub page: String,
    pub stars: u64,
    /// The days it was put on GitHub and last changed, as `YYYY-MM-DD`.
    pub created: String,
    pub updated: String,
    pub licence: Option<String>,
    /// What it adds: an address `crate::stores` reads. Empty for a theme.
    pub address: String,
    /// Its colours, for a theme.
    pub theme: Option<Theme>,
    /// The list of reported plugins could not be read, so nobody knows whether it is on it.
    pub unchecked: bool,
}

/// One that is not offered, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hidden {
    pub id: String,
    pub name: String,
    pub page: String,
    pub why: String,
    /// It is on the list of reported ones.
    pub reported: bool,
}

/// What people have shared, as far as this device can use it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Community {
    pub plugins: Vec<Plugin>,
    pub hidden: Vec<Hidden>,
    /// GitHub has more than were asked for.
    pub more: bool,
    /// The list of reported plugins was read. Where it was not, nothing is hidden for
    /// having been reported, and a client says so.
    pub reports_read: bool,
}

/// The ways to order them. The lately changed first is the one to start with: stars can
/// be bought, and most bought ones are there to pass off something harmful.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Order {
    Updated,
    Stars,
    Name,
}

impl Order {
    pub const ALL: [Order; 3] = [Order::Updated, Order::Stars, Order::Name];

    pub fn label(self) -> &'static str {
        match self {
            Order::Updated => "Recently updated",
            Order::Stars => "Stars on GitHub",
            Order::Name => "By name",
        }
    }

    pub fn sort(self, plugins: &mut [Plugin]) {
        match self {
            Order::Updated => plugins.sort_by(|a, b| b.updated.cmp(&a.updated)),
            Order::Stars => plugins.sort_by_key(|plugin| std::cmp::Reverse(plugin.stars)),
            Order::Name => plugins.sort_by_key(|plugin| plugin.name.to_lowercase()),
        }
    }
}

/// One plugin before it is added.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Look {
    pub plugin: Plugin,
    /// What adding it adds.
    pub offer: Offer,
    /// How many of its apps this device can have. `None` where that is not known before
    /// it is added (a Flatpak store's, an F-Droid repository's).
    pub here: Option<u64>,
    /// What it can do, and what to know before adding it.
    pub can: Vec<Fact>,
    pub risks: Vec<Fact>,
    /// Every website its recipes may ask.
    pub sites: Vec<String>,
}

// ---- its file ----

/// What is wrong with a plugin's file, in words for whoever it is hidden from.
const UNREADABLE: &str = "Its crumpet-plugin.json is missing or can't be read.";
const NEWER: &str = "It needs a newer Crumpet Market.";
const NO_SOURCE: &str = "It doesn't say where its apps are.";
const FALSE_NAME: &str = "It uses the name of a source Crumpet Market already has.";

impl Refused {
    /// The reason, for whoever would have used it.
    pub fn why(self) -> &'static str {
        match self {
            Refused::Unreadable => "Its colours are missing or can't be read.",
            Refused::HardToRead => "Its colours make some text hard to read.",
        }
    }
}

const SYSTEMS: [(&str, Os); 5] = [
    ("linux", Os::Linux),     // (not shown)
    ("windows", Os::Windows), // (not shown)
    ("macos", Os::MacOs),     // (not shown)
    ("android", Os::Android), // (not shown)
    ("ios", Os::Ios),         // (not shown)
];

/// Is this the name of a source everybody knows, or of Crumpet's own things, or one that
/// looks like it?
fn taken(name: &str) -> bool {
    let plain = |text: &str| looks(text).replace(' ', "");
    let name = plain(name);
    let known = SourceKind::ALL.iter().any(|kind| plain(kind.label()) == name);
    known || name.contains("crumpet") // (not shown)
}

/// The address a plugin's file names, whole: one of its own repository, or anywhere on
/// the internet over https. Never one on the person's own network, which somebody else's
/// plugin has no business asking.
fn address(at: &str, given: &str, key: &str) -> Option<String> {
    let given = given.trim();
    if given.is_empty() || given.contains("..") || given.contains('#') {
        return None;
    }
    let whole = own::whole(at, given).filter(|url| crate::recipe::on_a_website(url))?;
    let key = key.trim().to_lowercase();
    if key.is_empty() {
        return Some(whole);
    }
    if key.len() != 64 || !key.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    match crate::fdroid::link::parse(&whole) {
        // (An Android repository's link has its own way to name the key.)
        Some(link) if link.fingerprint.as_ref().is_none_or(|said| *said == key) => {
            Some(format!("{}?fingerprint={key}", link.address)) // (not shown)
        }
        Some(_) => None,
        None => Some(format!("{whole}#key={key}")),
    }
}

/// A plugin's file, read: what it is called, what it says of itself and what it adds.
struct Read {
    kind: Kind,
    name: String,
    about: String,
    address: String,
    theme: Option<Theme>,
}

/// Read one. An error is the reason to hide it, with its name where that much was read.
fn read(text: &str, at: &str, platform: &Platform) -> std::result::Result<Read, (String, String)> {
    let Ok(raw) = serde_json::from_str::<serde_json::Value>(text) else {
        return Err((String::new(), UNREADABLE.into()));
    };
    let name = line(raw["name"].as_str().unwrap_or(""), NAME);
    let no = |why: &str| Err((name.clone(), why.to_string()));
    let format = raw.get("format").map_or(Some(1), serde_json::Value::as_u64);
    let fits = published::range_of(&raw).is_some_and(|range| range.fits(published::VERSION));
    if format.is_some_and(|format| format > u64::from(FORMAT)) || !fits {
        return no(NEWER);
    }
    let theme = Theme::read(&raw);
    let Ok(file) = serde_json::from_value::<File>(raw) else { return no(UNREADABLE) };
    if name.is_empty() || file.kind.is_empty() {
        return no(UNREADABLE);
    }
    let Some(kind) = Kind::of(&file.kind) else { return no(NEWER) };
    if taken(&name) {
        return no(FALSE_NAME);
    }
    let systems: Vec<Os> = file
        .systems
        .iter()
        .filter_map(|word| SYSTEMS.iter().find(|(name, _)| name.eq_ignore_ascii_case(word)).map(|(_, os)| *os))
        .collect();
    if !file.systems.is_empty() && !systems.contains(&platform.os) {
        let theirs: Vec<&str> = systems.iter().map(|os| os.label()).collect();
        return match theirs.is_empty() {
            true => no(NEWER),
            false => Err((name, format!("Its apps are for {}, not for this device.", theirs.join(", ")))),
        };
    }
    let about = line(&file.summary, ABOUT);
    if kind == Kind::Theme {
        return match theme {
            Err(refused) => no(refused.why()),
            Ok(theme) => Ok(Read { kind, name, about, address: String::new(), theme: Some(theme) }),
        };
    }
    let Some(address) = address(at, &file.source, &file.key) else { return no(NO_SOURCE) };
    Ok(Read { kind, name, about, address, theme: None })
}

/// What is wrong with a plugin's file, for whoever is writing it. Empty: nothing.
pub fn problems(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let written = match serde_json::from_str::<serde_json::Value>(text) {
        Ok(written) => written,
        Err(e) => return vec![e.to_string()],
    };
    if written.get("systems").is_some_and(|systems| !systems.is_array()) {
        let why = "\"systems\" has to be a list, such as [\"linux\", \"windows\"]"; // (not shown)
        found.push(why.into());
    }
    if written.get("format").is_none() {
        let why = "it has no \"format\", which is 1"; // (not shown)
        found.push(why.into());
    }
    for (field, most) in [("name", NAME), ("summary", ABOUT)] {
        if written[field].as_str().is_some_and(|text| text.chars().count() > most) {
            let why = format!("its {field} is longer than {most} letters, and is cut there"); // (not shown)
            found.push(why);
        }
    }
    let systems = written["systems"].as_array().cloned().unwrap_or_default();
    for word in systems.iter().map(|word| word.as_str().unwrap_or("")) {
        if !SYSTEMS.iter().any(|(name, _)| name.eq_ignore_ascii_case(word)) {
            found.push(format!(
                "no system \"{word}\"; there are linux, windows, macos, android and ios" // (not shown)
            ));
        }
    }
    // Read as on each system it says it is for, so that being for another is no fault.
    let mut everywhere = written.clone();
    everywhere.as_object_mut().map(|file| file.remove("systems")); // (not shown)
    let platform = Platform::preset("linux-x64-arch").unwrap_or_else(Platform::detect); // (not shown)
    let at = format!("{RAW}owner/name/HEAD/{FILE}"); // (not shown)
    if let Err((_, why)) = read(&everywhere.to_string(), &at, &platform) {
        found.push(why);
    }
    if written["type"] == "theme" {
        // (not shown)
        found.extend(crate::themes::problems(&written));
    }
    if written["summary"].as_str().unwrap_or("").trim().is_empty() {
        let why = "it has no summary, so its card says nothing of what it is"; // (not shown)
        found.push(why.into());
    }
    found
}

// ---- those reported ----

const HARMFUL: &str = "It was reported for harmful apps.";
const PRETENDS: &str = "It was reported for pretending to be somebody else.";
const RIGHTS: &str = "It was reported for apps its maker has no right to share.";

/// Why a plugin is on the list of reported ones.
fn reason(word: &str) -> &'static str {
    match word {
        "harmful" => HARMFUL,   // (not shown)
        "pretends" => PRETENDS, // (not shown)
        "rights" => RIGHTS,     // (not shown)
        _ => "It was reported.",
    }
}

/// The reported plugins, by repository in small letters, each with the reason. An entry
/// `owner/*` stands for everything of theirs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Reported(BTreeMap<String, &'static str>);

impl Reported {
    pub fn read(text: &str) -> Option<Reported> {
        // (Another answer, such as a server's word on its trouble, is no empty list.)
        let whole = serde_json::from_str::<serde_json::Value>(text).ok()?;
        whole["plugins"].as_array()?;
        let listed = published::entries(text, "plugins")?; // (not shown)
        let entry = |entry: &serde_json::Value| {
            let id = entry["id"].as_str()?.trim().to_lowercase();
            (!id.is_empty()).then(|| (id, reason(entry["why"].as_str().unwrap_or(""))))
        };
        Some(Reported(listed.iter().filter_map(entry).collect()))
    }

    /// Why this one is on the list. `None`: it is not.
    pub fn why(&self, id: &str) -> Option<&'static str> {
        let id = id.to_lowercase();
        let owner = id.split('/').next().unwrap_or("");
        self.0.get(&id).or_else(|| self.0.get(&format!("{owner}/*"))).copied()
    }
}

/// The list as it is published now. `None` where it could not be had.
pub fn reported(http: &dyn Http) -> Option<Reported> {
    Reported::read(&http.get(REPORTED).ok()?)
}

// ---- finding them ----

#[derive(Deserialize)]
struct Found {
    #[serde(default)]
    total_count: u64,
    #[serde(deserialize_with = "crate::source::each")]
    items: Vec<Repo>,
}

#[derive(Deserialize)]
struct Repo {
    name: String,
    full_name: String,
    owner: Owner,
    #[serde(default)]
    stargazers_count: u64,
    #[serde(default)]
    created_at: String,
    /// When something was last put in it. (`updated_at` moves with every star.)
    #[serde(default)]
    pushed_at: String,
    #[serde(default)]
    license: Option<License>,
}

#[derive(Deserialize)]
struct Owner {
    login: String,
}

#[derive(Deserialize)]
struct License {
    #[serde(default)]
    spdx_id: Option<String>,
}

fn day(time: &str) -> String {
    time.get(..10).unwrap_or("").to_string()
}

impl Repo {
    fn page(&self) -> String {
        format!("https://github.com/{}", self.full_name)
    }

    fn hidden(&self, name: String, why: impl Into<String>) -> Hidden {
        let name = if name.is_empty() { self.name.clone() } else { name };
        Hidden { id: self.full_name.clone(), name, page: self.page(), why: why.into(), reported: false }
    }

    /// Read its file: a plugin, or the reason it is none for this device.
    fn plugin(&self, http: &dyn Http, platform: &Platform) -> std::result::Result<Plugin, Hidden> {
        let at = format!("{RAW}{}/HEAD/{FILE}", self.full_name);
        let text = http.get(&at).map_err(|e| match e {
            Error::NotFound(_) => self.hidden(String::new(), UNREADABLE),
            // Not its fault: it is there, and could not be read just now.
            other => self.hidden(String::new(), other.told("").summary),
        })?;
        let read = read(&text, &at, platform).map_err(|(name, why)| self.hidden(name, why))?;
        let licence = self.license.as_ref().and_then(|licence| licence.spdx_id.clone());
        Ok(Plugin {
            id: self.full_name.clone(),
            kind: read.kind,
            name: read.name,
            about: read.about,
            by: self.owner.login.clone(),
            page: self.page(),
            stars: self.stargazers_count,
            created: day(&self.created_at),
            updated: day(&self.pushed_at),
            licence: licence.filter(|id| !id.is_empty() && id != "NOASSERTION"), // (not shown)
            address: read.address,
            theme: read.theme,
            unchecked: false,
        })
    }
}

fn valid(repo: &Repo) -> bool {
    crate::model::valid_key(SourceKind::GitHub, &repo.full_name)
}

/// Ask GitHub for the plugins people have shared, and read each one's file.
pub fn community(http: &Arc<dyn Http>, platform: &Platform) -> Result<Community> {
    let q = format!("topic:{TOPIC} archived:false"); // (not shown)
    let url = format!(
        "{}/search/repositories?q={}&sort=updated&order=desc&per_page={AT_MOST}",
        crate::http::github_api().trim_end_matches('/'),
        url_encode(&q)
    );
    let found: Found = serde_json::from_str(&http.get(&url)?)?;
    let reported = reported(http.as_ref());
    let reports_read = reported.is_some();
    let reported = reported.unwrap_or_default();
    let mut all = Community { more: found.total_count > AT_MOST as u64, reports_read, ..Default::default() };
    let mut left = Vec::new();
    for repo in found.items.into_iter().filter(valid) {
        match reported.why(&repo.full_name) {
            Some(why) => all.hidden.push(Hidden { reported: true, ..repo.hidden(String::new(), why) }),
            None => left.push(repo),
        }
    }
    for some in left.chunks(AT_ONCE) {
        let read = std::thread::scope(|scope| {
            let asked: Vec<_> = some.iter().map(|repo| scope.spawn(|| repo.plugin(http.as_ref(), platform))).collect();
            asked.into_iter().filter_map(|one| one.join().ok()).collect::<Vec<_>>()
        });
        for one in read {
            match one {
                Ok(plugin) => all.plugins.push(plugin),
                Err(hidden) => all.hidden.push(hidden),
            }
        }
    }
    all.plugins.iter_mut().for_each(|plugin| plugin.unchecked = !reports_read);
    Order::Updated.sort(&mut all.plugins);
    Ok(all)
}

/// GitHub's own form for reporting a repository, as its help names it
/// (docs.github.com, "Reporting abuse or spam").
pub const REPORT: &str =
    "https://support.github.com/contact/report-abuse?category=report-abuse&report=other&report_type=unspecified";

/// The repository an address names, where it is a page of GitHub's: `owner/name`.
pub fn repository(text: &str) -> Option<String> {
    let text = text.trim();
    let rest = text.strip_prefix("https://").or_else(|| text.strip_prefix("http://")).unwrap_or(text);
    let rest = rest.strip_prefix("www.").unwrap_or(rest).strip_prefix("github.com/")?;
    let rest = rest.split(['?', '#']).next().unwrap_or("");
    let mut parts = rest.split('/').filter(|part| !part.is_empty());
    let id = format!("{}/{}", parts.next()?, parts.next()?.trim_end_matches(".git"));
    // (A file in a repository, or one of its releases, is an address of its own.)
    (parts.next().is_none() && crate::model::valid_key(SourceKind::GitHub, &id)).then_some(id)
}

/// The plugin in this repository, whether or not it is filed under the topic. A reported
/// one, or one that is not for this device, is refused with the reason. Where the list of
/// reported ones can't be read, that is said (`Plugin::unchecked`).
pub fn in_repository(http: &Arc<dyn Http>, id: &str, platform: &Platform) -> Result<Plugin> {
    let url = format!("{}/repos/{id}", crate::http::github_api().trim_end_matches('/'));
    let repo: Repo = serde_json::from_str(&http.get(&url)?)?;
    let reported = reported(http.as_ref());
    if let Some(why) = reported.as_ref().and_then(|reported| reported.why(&repo.full_name)) {
        return Err(refused(why));
    }
    let plugin = repo.plugin(http.as_ref(), platform).map_err(|hidden| Told::new(hidden.why))?;
    Ok(Plugin { unchecked: reported.is_none(), ..plugin })
}

fn refused(why: &str) -> Error {
    Told::new(why).detail("Crumpet Market doesn't add plugins that are on its list of reported ones.").into()
}

/// The repositories an address may be in, where it is one of GitHub's: for looking them up
/// however the address is written.
fn repositories_of(address: &str) -> Vec<String> {
    let address = address.trim();
    let rest = address.split_once("://").map_or(address, |(_, rest)| rest);
    let rest = rest.split(['?', '#']).next().unwrap_or("").replace('\\', "/");
    let (host, path) = rest.split_once('/').unwrap_or((&rest, ""));
    let host = host.split(':').next().unwrap_or("").trim_end_matches('.').to_ascii_lowercase();
    let mut parts: Vec<String> = Vec::new();
    for part in crate::demo::url_decode(&format!("{path}/")).split('/') {
        match part {
            "" | "." => {}
            ".." => drop(parts.pop()),
            part => parts.push(part.trim_end_matches(".git").to_string()), // (not shown)
        }
    }
    let part = |at: usize| parts.get(at).map_or("", String::as_str);
    match (host.as_str(), host.strip_suffix(".github.io")) {
        (
            "github.com" | "www.github.com" | "raw.githubusercontent.com" | "raw.github.com" | "codeload.github.com",
            _,
        ) => vec![format!("{}/{}", part(0), part(1))],
        // (A folder of the owner's own site, or a repository's.)
        (_, Some(owner)) => vec![format!("{owner}/{}", part(0)), format!("{owner}/{owner}.github.io")],
        _ => Vec::new(),
    }
}

/// Refuse an address in a repository that was reported, given as an address and not as
/// a plugin. Any other address is no business of that list's. Whether the list could not
/// be read, where it should have been.
pub(crate) fn not_reported(http: &dyn Http, address: &str) -> Result<bool> {
    let repositories = repositories_of(address);
    if repositories.is_empty() {
        return Ok(false);
    }
    let Some(reported) = reported(http) else { return Ok(true) };
    match repositories.iter().find_map(|id| reported.why(id)) {
        Some(why) => Err(refused(why)),
        None => Ok(false),
    }
}

// ---- before one is added ----

fn fact(mark: Mark, about: About, text: impl Into<String>) -> Fact {
    Fact { mark, about, text: text.into(), permissions: Vec::new() }
}

/// A plugin that says it is one kind, and has another behind its address.
pub(crate) fn not_as_it_says(plugin: &Plugin) -> Error {
    Told::new("This plugin isn't what it says it is.")
        .detail(format!("Its crumpet-plugin.json says it is one kind, and {} has another.", plugin.address))
        .into()
}

/// Is it lately put on GitHub? Said of every plugin that is.
fn is_new(plugin: &Plugin, now: u64) -> Option<Fact> {
    let new = days_since(&plugin.created, now).is_some_and(|days| days < NEW_FOR);
    new.then(|| fact(Mark::Risk, About::Review, "It has been on GitHub for less than a month."))
}

/// Said of what is on GitHub where the list of reported plugins could not be read.
pub const UNCHECKED: &str = "Crumpet Market couldn't check whether it has been reported.";

fn is_unchecked(unchecked: bool) -> Option<Fact> {
    unchecked.then(|| fact(Mark::Risk, About::Review, UNCHECKED))
}

/// What a theme can do, and what to know before it is added.
pub fn look_at_theme(plugin: &Plugin, now: u64) -> (Vec<Fact>, Vec<Fact>) {
    let mut can = vec![
        fact(Mark::Good, About::Access, "It changes Crumpet Market's colours, and nothing else."),
        fact(Mark::Good, About::Access, "It can't run anything by itself, or change your other plugins."),
    ];
    match plugin.theme {
        Some(Theme { light: None, .. }) => {
            can.push(fact(Mark::Note, About::Access, "It has dark colours only. Light pages stay as they are."))
        }
        Some(Theme { dark: None, .. }) => {
            can.push(fact(Mark::Note, About::Access, "It has light colours only. Dark pages stay as they are."))
        }
        _ => {}
    }
    let mut know =
        vec![fact(Mark::Good, About::Review, "Crumpet Market has measured that its text can be read on its colours.")];
    know.extend(is_unchecked(plugin.unchecked));
    know.extend(is_new(plugin, now));
    know.push(fact(
        Mark::Good,
        About::Updates,
        "Its colours stay as they are now, even if its maker changes them later.",
    ));
    (can, know)
}

/// How many recipes that are left out are named one by one, and how many websites.
const NAMED: usize = 6;
const SITES: usize = 20;

/// What a list of recipes asks, and which of them are left out.
fn of_recipes(recipes: &own::Recipes) -> Vec<Fact> {
    let sites = recipes.hosts.iter().take(SITES).cloned().collect::<Vec<_>>().join(", ");
    // (How many is said, so that none is out of sight without a word. `Look::sites` has all.)
    let from = match recipes.hosts.len() {
        many if many > SITES => format!("Its apps are downloaded from {many} websites, among them {sites}."),
        _ => format!("Its apps are downloaded from {sites}."),
    };
    let mut facts = vec![
        fact(Mark::Risk, About::Download, from),
        fact(
            Mark::Risk,
            About::Review,
            "Crumpet Market doesn't check that these websites are the makers' own, and the plugin can change them later.",
        ),
    ];
    for (name, why) in recipes.left_out.iter().take(NAMED) {
        let name = line(name, 60);
        facts.push(fact(
            Mark::Note,
            About::Review,
            match why {
                LeftOut::Unreadable => {
                    format!("{name} is left out: its recipe can't be read, or needs a newer Crumpet Market.")
                }
                LeftOut::Network => format!("{name} is left out: its recipe names something other than a website."),
                LeftOut::FalseName => {
                    format!("{name} is left out: Crumpet Market already has a recipe for an app of that name.")
                }
            },
        ));
    }
    if let Some(more) = recipes.left_out.len().checked_sub(NAMED).filter(|more| *more > 0) {
        facts.push(fact(Mark::Note, About::Review, format!("Left out as well: {more}.")));
    }
    facts
}

/// What was seen behind a plugin's address.
#[derive(Debug, Default)]
pub(crate) struct Seen {
    pub here: Option<u64>,
    /// It has a search of its own.
    pub searches: bool,
    pub recipes: Option<own::Recipes>,
}

/// What a store's offer comes to as a plugin: under the plugin's name, with what it can
/// do and what to know first.
pub(crate) fn look(plugin: &Plugin, offer: Offer, seen: Seen, system: &str, now: u64) -> Look {
    let source = match &offer.accepted {
        Accepted::Flatpak(_) => SourceKind::FlatpakStore,
        Accepted::Repository(_) => SourceKind::Repo,
        Accepted::List(_) => SourceKind::Own,
    };
    let mut can = vec![
        fact(Mark::Good, About::Access, "It adds its apps to your searches and to the home page."),
        fact(Mark::Good, About::Access, "It can't run anything by itself, or change your other plugins."),
    ];
    if seen.searches {
        can.push(fact(Mark::Note, About::Access, "It has a search of its own: what you search for is sent to it."));
    }
    let who =
        format!("Only {} decides what is in it. Crumpet Market checks neither the plugin nor its apps.", plugin.by);
    let mut risks = vec![fact(Mark::Risk, About::Review, who)];
    risks.extend(is_unchecked(plugin.unchecked || offer.unchecked));
    risks.extend(seen.recipes.iter().flat_map(of_recipes));
    risks.extend(is_new(plugin, now));
    let reach = safety::of_source(source, system).into_iter().find(|fact| fact.about == About::Access);
    risks.extend(reach.map(|reach| match source {
        // (Said of the apps: the plugin itself has just been said to run nothing.)
        SourceKind::Own => fact(
            Mark::Risk,
            About::Access,
            "Its apps aren't sandboxed: each can access your files and anything else you can.",
        ),
        _ => reach,
    }));
    risks.push(match offer.fingerprint {
        Some(_) => {
            fact(Mark::Good, About::Download, "Its list is signed, and nothing signed with another key is accepted.")
        }
        None => {
            fact(Mark::Note, About::Download, "Its list isn't signed, so nobody can tell if someone else changed it.")
        }
    });
    let sites = seen.recipes.map(|recipes| recipes.hosts).unwrap_or_default();
    Look { plugin: plugin.clone(), offer, here: seen.here, can, risks, sites }
}

#[cfg(test)]
mod tests;
