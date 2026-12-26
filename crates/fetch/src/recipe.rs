//! Recipes: how to get an app that is on no store, only on its maker's website.
//!
//! A recipe is a small file that says where the maker publishes the app, how to read
//! which version is current, and where the files for each kind of device are. Anyone
//! can write one and share it: they are kept in a public repository
//! (<https://github.com/OnCrumpet/Crumpet-Fetch-Recipes>), which publishes them all as one
//! list that Crumpet Market fetches. The format is in `docs/RECIPES.md`.
//!
//! A recipe is data and never a program. It can do three things, each of which reads
//! one address: look in a page for a pattern, see where an address redirects to, and
//! pick a value out of a JSON answer. Every address it reads or hands over for
//! download must be https and at one of the hosts the recipe names, so that a recipe
//! which says it is for one maker cannot fetch from somewhere else. [What the maker's
//! own server then redirects a download to is followed: the maker decides that, as it
//! decides what is in the file.]
//!
//! What this file says when a recipe is wrong or no longer works is for whoever
//! writes recipes, at a terminal, in English. `scripts/i18n.py` leaves this file out.

use crate::http::Http;
use serde::{Deserialize, Serialize};

/// The newest form of recipe this version of Crumpet Market reads. A recipe that says it is
/// newer is left out, so the list can move on without breaking older Bilbys.
pub const FORMAT: u32 = 2;

/// The form a recipe that offers a torrent is written in at the least. A Crumpet Market from
/// before torrents reads up to form 1 and took a `.torrent` for a program to run:
/// in form 2 it leaves the whole recipe out, which is what it should do.
pub const FORMAT_WITH_TORRENTS: u32 = 2;

/// Where the shared recipes are published as one list, in the form this copy reads
/// (see `crate::published`): entries may say which versions of Crumpet Fetch they are
/// for, and stand side by side.
pub const SHARED: &str = "https://raw.githubusercontent.com/OnCrumpet/Crumpet-Fetch-Recipes/published/index-v2.json";

/// The list as releases before 0.11 read it: one entry for each id, each one for
/// them. Read here only where the newer cannot be had, so that a copy reaching the
/// repository before it publishes the newer list still has the shared recipes.
pub const SHARED_BEFORE: &str =
    "https://raw.githubusercontent.com/OnCrumpet/Crumpet-Fetch-Recipes/published/index.json";

fn first_format() -> u32 {
    1
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct Recipe {
    #[serde(default = "first_format")]
    pub format: u32,
    /// The versions of Crumpet Fetch this copy of the recipe is for (`>=0.11.0`), so
    /// that another copy for other versions can stand beside it. Every version where
    /// it says none. (Releases before 0.11 do not look at it: what they read is put
    /// together for them, see `docs/VERSIONING.md`.)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fetch: Option<String>,
    /// What the app is called in ids (`recipe:<id>`), and what its file is named.
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub summary: String,
    /// Who makes the app.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub author: String,
    pub homepage: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    /// The only hosts this recipe may read from or download from. A host stands for
    /// the names under it too: `example.com` covers `cdn.example.com`.
    pub hosts: Vec<String>,
    pub version: Where,
    pub files: Vec<File>,
}

/// One file the maker publishes. Which device it suits is worked out from its name,
/// exactly as for a release on a code host.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct File {
    /// What to call the file, where its address does not end in a telling name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub url: Where,
    /// The file's SHA-256, where the maker publishes one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<Where>,
    /// A package file that sets up its maker's own software source when installed
    /// (Chrome's adds `dl.google.com`, so that it updates with the system): that
    /// source's host, one of the recipe's own. Said on the page before it is
    /// installed; a package that sets one up unannounced is not installed. (An older
    /// Crumpet Market reads a recipe with it and passes it by.)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adds_source: Option<String>,
}

/// A value: written out, or looked up.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(untagged)]
pub enum Where {
    Fixed(String),
    Found(Lookup),
}

/// One look at one address. Exactly one of `page`, `redirect` and `json` is given.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Lookup {
    /// A page to read; `find` picks the value out of its text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<String>,
    /// An address that redirects; the value is where it leads, or what `find` picks
    /// out of that address.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub redirect: Option<String>,
    /// An address that answers with JSON; `at` names the value in it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub json: Option<String>,
    /// A regular expression whose first group is the value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub find: Option<String>,
    /// Which match to take when the pattern is found more than once: `first` (as when
    /// nothing is said), `last`, or `newest`, the one that is the highest version.
    /// For a page that lists every release, such as a folder of downloads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pick: Option<String>,
    /// The way to the value: names and list positions joined by dots, `files.0.url`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
}

/// What running a recipe found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub version: String,
    pub files: Vec<FoundFile>,
    /// Files the recipe lists that could not be found this time, each with the reason.
    pub missing: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundFile {
    pub name: String,
    pub url: String,
    pub sha256: Option<String>,
    /// See [`File::adds_source`].
    pub adds_source: Option<String>,
}

/// The host of an https address, in lower case. `None` for anything else: another
/// scheme, a name and password before the host, a port, or characters that do not
/// belong in an address.
pub fn host_of(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://")?;
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    let plain = url.len() <= 2000 && url.chars().all(|c| c.is_ascii_graphic());
    let named = host.contains('.')
        && host.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.')
        && !host.is_empty();
    (plain && named).then(|| host.to_ascii_lowercase())
}

/// Is this id one a recipe may have? Lower-case letters, digits and hyphens.
pub fn valid_id(id: &str) -> bool {
    (1..=60).contains(&id.len())
        && !id.starts_with('-')
        && !id.ends_with('-')
        && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// A version is put into addresses and file names, so only what is safe there counts.
fn valid_version(version: &str) -> bool {
    (1..=60).contains(&version.len())
        && version.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+'))
}

fn with_version(text: &str, version: Option<&str>) -> String {
    match version {
        Some(version) => text.replace("{version}", version),
        None => text.to_string(),
    }
}

/// An address found in a page, made whole against the page's own.
fn whole(base: &str, link: &str) -> String {
    // A page's links are written for HTML, where an ampersand is spelled out.
    let link = link.trim().replace("&amp;", "&");
    if link.starts_with("https://") || link.starts_with("http://") {
        return link;
    }
    if let Some(rest) = link.strip_prefix("//") {
        return format!("https://{rest}");
    }
    let origin_end = base.find("://").map(|at| at + 3).unwrap_or(0);
    let path_start = base[origin_end..].find(['/', '?', '#']).map(|at| origin_end + at).unwrap_or(base.len());
    if link.starts_with('/') {
        return format!("{}{link}", &base[..path_start]);
    }
    // Beside the page: everything up to the last slash of its path.
    let path = base[path_start..].split(['?', '#']).next().unwrap_or("");
    let folder = path.rfind('/').map(|at| &path[..=at]).unwrap_or("/");
    format!("{}{folder}{link}", &base[..path_start])
}

impl Recipe {
    /// May this recipe read or download from that address?
    pub fn allows(&self, url: &str) -> bool {
        host_of(url).is_some_and(|host| {
            self.hosts.iter().any(|allowed| {
                let allowed = allowed.to_ascii_lowercase();
                host == allowed || host.ends_with(&format!(".{allowed}"))
            })
        })
    }

    /// What is wrong with the recipe as written, without fetching anything. `None`
    /// when it can be used.
    pub fn problem(&self) -> Option<String> {
        if self.format == 0 || self.format > FORMAT {
            return Some(format!(
                "it is written in form {}, and this Crumpet Market reads up to form {FORMAT}",
                self.format
            ));
        }
        if !valid_id(&self.id) {
            return Some("its id must be lower-case letters, digits and hyphens, sixty at most".into());
        }
        if self.fetch.as_deref().is_some_and(|range| crate::published::Range::parse(range).is_none()) {
            return Some("its \"fetch\" must be a range of versions such as \">=0.11.0\"".into());
        }
        if self.name.trim().is_empty() || self.name.len() > 80 {
            return Some("it needs a name of at most eighty characters".into());
        }
        if self.summary.len() > 200 {
            return Some("its summary is longer than two hundred characters".into());
        }
        if self.hosts.is_empty() || self.hosts.len() > 8 {
            return Some("it must name between one and eight hosts".into());
        }
        for host in &self.hosts {
            // A host with no dot would stand for every site under an ending like "com".
            if host_of(&format!("https://{host}/")).is_none() || host.starts_with('.') || host.ends_with('.') {
                return Some(format!("\"{host}\" is not a host name such as example.com"));
            }
        }
        if !self.allows(&self.homepage) {
            return Some("its homepage must be an https address at one of its hosts".into());
        }
        if let Some(icon) = &self.icon {
            if !self.allows(icon) {
                return Some("its icon must be an https address at one of its hosts".into());
            }
        }
        if let Some(problem) = self.value_problem("version", &self.version, false) {
            return Some(problem);
        }
        if let Where::Fixed(version) = &self.version {
            if !valid_version(version) {
                return Some("its version may hold only letters, digits and . - _ +".into());
            }
        }
        if self.files.is_empty() || self.files.len() > 40 {
            return Some("it must list between one and forty files".into());
        }
        for (at, file) in self.files.iter().enumerate() {
            let what = format!("file {}", at + 1);
            // A torrent, by its name or by where its address ends.
            let ends_as_torrent =
                |text: &str| text.split(['?', '#']).next().unwrap_or("").to_lowercase().ends_with(".torrent");
            let torrent = file.name.as_deref().is_some_and(ends_as_torrent)
                || matches!(&file.url, Where::Fixed(address) if ends_as_torrent(address));
            if torrent && self.format < FORMAT_WITH_TORRENTS {
                return Some(format!(
                    "{what} is a torrent, so the recipe must say \"format\": {FORMAT_WITH_TORRENTS}: an older Crumpet Market would take the torrent for a program"
                ));
            }
            if let Some(problem) = self.value_problem(&format!("the address of {what}"), &file.url, true) {
                return Some(problem);
            }
            if let Some(sum) = &file.sha256 {
                if let Some(problem) = self.value_problem(&format!("the checksum of {what}"), sum, false) {
                    return Some(problem);
                }
            }
            if file
                .name
                .as_deref()
                .is_some_and(|name| name.is_empty() || name.len() > 150 || name.contains(['/', '\\']))
            {
                return Some(format!("the name of {what} must be a plain file name"));
            }
            // A software source is trusted by the whole system from then on: only one
            // of the hosts this recipe already names, written plainly.
            if let Some(source) = &file.adds_source {
                let plain = host_of(&format!("https://{source}/")).is_some_and(|host| host == *source);
                if !plain || !self.allows(&format!("https://{source}/")) {
                    return Some(format!(
                        "the software source of {what} must be one of its hosts, such as example.com"
                    ));
                }
            }
        }
        None
    }

    fn value_problem(&self, what: &str, value: &Where, is_address: bool) -> Option<String> {
        let lookup = match value {
            Where::Fixed(text) if is_address && !self.allows(&with_version(text, Some("1"))) => {
                return Some(format!("{what} must be an https address at one of its hosts"));
            }
            Where::Fixed(text) if text.is_empty() => return Some(format!("{what} is empty")),
            Where::Fixed(_) => return None,
            Where::Found(lookup) => lookup,
        };
        let given = [&lookup.page, &lookup.redirect, &lookup.json];
        let Some(address) =
            given.iter().copied().flatten().next().filter(|_| given.iter().copied().flatten().count() == 1)
        else {
            return Some(format!("{what} must give exactly one of \"page\", \"redirect\" and \"json\""));
        };
        if !self.allows(&with_version(address, Some("1"))) {
            return Some(format!("{what} reads {address}, which is not an https address at one of its hosts"));
        }
        if !matches!(lookup.pick.as_deref(), None | Some("first" | "last" | "newest")) {
            return Some(format!("the \"pick\" of {what} must be \"first\", \"last\" or \"newest\""));
        }
        if lookup.pick.is_some() && lookup.find.is_none() {
            return Some(format!("{what} has a \"pick\" and no \"find\" to pick among"));
        }
        if lookup.json.is_some() {
            if lookup.at.as_deref().is_none_or(str::is_empty) || lookup.find.is_some() {
                return Some(format!("{what} reads JSON, so it needs \"at\" and no \"find\""));
            }
            return None;
        }
        if lookup.at.is_some() {
            return Some(format!("{what} has an \"at\", which is only for JSON"));
        }
        match &lookup.find {
            None if lookup.page.is_some() => Some(format!("{what} reads a page, so it needs a \"find\"")),
            None => None,
            // As it will be used: with a version where the pattern asks for one.
            Some(pattern) => match pattern_of(&with_version(pattern, Some("1"))) {
                Ok(_) => None,
                Err(why) => Some(format!("the \"find\" of {what} {why}")),
            },
        }
    }

    /// Follow the recipe: read the current version and the address of every file.
    /// Fails when the version cannot be read or no file at all can be found, and says
    /// which and why in words for whoever mends the recipe: they are printed at a
    /// terminal and are not translated. The store says something plainer.
    pub fn run(&self, http: &dyn Http) -> std::result::Result<Found, String> {
        if let Some(problem) = self.problem() {
            return Err(format!("the recipe cannot be used: {problem}"));
        }
        let version = self.look(http, &self.version, None, false).map_err(|why| format!("version: {why}"))?;
        if !valid_version(&version) {
            return Err(format!("version: what it found, \"{}\", is not a version", short(&version)));
        }
        let mut files = Vec::new();
        let mut missing = Vec::new();
        for (at, file) in self.files.iter().enumerate() {
            match self.file(http, file, &version) {
                Ok(found) => files.push(found),
                Err(why) => missing.push(format!("file {}: {why}", at + 1)),
            }
        }
        if files.is_empty() {
            return Err(format!("files: {}", missing.join("; ")));
        }
        Ok(Found { version, files, missing })
    }

    fn file(&self, http: &dyn Http, file: &File, version: &str) -> std::result::Result<FoundFile, String> {
        let url = self.look(http, &file.url, Some(version), true)?;
        if !self.allows(&url) {
            return Err(format!("it led to {}, which is not one of the recipe's hosts", short(&url)));
        }
        let from_url = url.split(['?', '#']).next().unwrap_or("").rsplit('/').next().unwrap_or("").to_string();
        let name = file.name.as_deref().map(|name| with_version(name, Some(version))).unwrap_or(from_url);
        if name.is_empty() {
            return Err("its address does not end in a file name, and the recipe gives none".into());
        }
        let sha256 = match &file.sha256 {
            None => None,
            Some(sum) => {
                let hex = self.look(http, sum, Some(version), false)?.to_ascii_lowercase();
                if hex.len() != 64 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
                    return Err(format!("what it found for a checksum, \"{}\", is not a SHA-256", short(&hex)));
                }
                Some(hex)
            }
        };
        Ok(FoundFile { name, url, sha256, adds_source: file.adds_source.clone() })
    }

    /// One value. `is_address`: what is found is a link, to be made whole against the
    /// address it was found at.
    fn look(
        &self,
        http: &dyn Http,
        value: &Where,
        version: Option<&str>,
        is_address: bool,
    ) -> std::result::Result<String, String> {
        let lookup = match value {
            Where::Fixed(text) => return Ok(with_version(text, version)),
            Where::Found(lookup) => lookup,
        };
        let address =
            [&lookup.page, &lookup.redirect, &lookup.json].into_iter().flatten().next().ok_or("nothing to read")?;
        let address = with_version(address, version);
        if !self.allows(&address) {
            return Err(format!("{} is not one of the recipe's hosts", short(&address)));
        }
        let picked = |text: &str| -> std::result::Result<String, String> {
            let pattern = lookup.find.as_deref().ok_or("no pattern")?;
            let pattern = pattern_of(&with_version(pattern, version.map(regex::escape).as_deref()))?;
            let mut matches =
                pattern.captures_iter(text).filter_map(|found| found.get(1)).map(|group| group.as_str().trim());
            let found = match lookup.pick.as_deref() {
                Some("last") => matches.last(),
                // What cannot be read as a version loses to what can.
                Some("newest") => matches.reduce(|best, one| match crate::version::compare(one, best) {
                    Some(std::cmp::Ordering::Greater) => one,
                    None if crate::version::compare(best, best).is_none() => one,
                    _ => best,
                }),
                _ => matches.next(),
            };
            found
                .filter(|value| !value.is_empty())
                .map(str::to_string)
                .ok_or_else(|| format!("nothing at {} matches the pattern", short(&address)))
        };
        let value = if lookup.json.is_some() {
            let text = http.get(&address).map_err(|e| e.to_string())?;
            let json: serde_json::Value =
                serde_json::from_str(&text).map_err(|_| format!("{} did not answer with JSON", short(&address)))?;
            let path = lookup.at.as_deref().unwrap_or("");
            let mut here = &json;
            for step in path.split('.') {
                here = match step.parse::<usize>() {
                    Ok(position) if here.is_array() => here.get(position),
                    _ => here.get(step),
                }
                .ok_or_else(|| format!("the answer of {} has no \"{path}\"", short(&address)))?;
            }
            match here {
                serde_json::Value::String(text) => text.trim().to_string(),
                serde_json::Value::Number(number) => number.to_string(),
                _ => return Err(format!("\"{path}\" in the answer of {} is not a text or a number", short(&address))),
            }
        } else if lookup.redirect.is_some() {
            let landed = http.lands_at(&address).map_err(|e| e.to_string())?;
            match lookup.find {
                Some(_) => picked(&landed)?,
                None => landed,
            }
        } else {
            picked(&http.get(&address).map_err(|e| e.to_string())?)?
        };
        if value.is_empty() || value.len() > 2000 {
            return Err(format!("what was found at {} is empty or far too long", short(&address)));
        }
        Ok(if is_address { whole(&address, &value) } else { value })
    }
}

/// A pattern as the recipe wrote it, ready to use, or what is wrong with it.
fn pattern_of(pattern: &str) -> std::result::Result<regex::Regex, String> {
    if pattern.len() > 400 {
        return Err("is longer than four hundred characters".into());
    }
    // The size limit keeps a pattern from growing into something huge when built.
    let built = regex::RegexBuilder::new(pattern)
        .size_limit(1 << 20)
        .build()
        .map_err(|_| "is not a regular expression Crumpet Market can read".to_string())?;
    if built.captures_len() < 2 {
        return Err("needs a group in brackets around the part that is wanted".into());
    }
    Ok(built)
}

/// The start of a text, for saying what was found without printing a whole page.
fn short(text: &str) -> String {
    let cut: String = text.chars().take(120).collect();
    if cut.len() < text.len() {
        format!("{cut}…")
    } else {
        cut
    }
}

// ---- recipes nobody of ours has read ----

/// Why a recipe on somebody else's list is left out. The shared recipes are read by a
/// person before they are published; these are not, so more is asked of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeftOut {
    /// It can't be used as it is written, or needs a newer Crumpet Fetch.
    Unreadable,
    /// It names a host that is not a website everybody sees.
    Network,
    /// It has the name of an app there is a shared recipe for. (Also with the same
    /// website: many a maker's host has other people's files on it too.)
    FalseName,
}

/// The names and ids of the apps there are shared recipes for, as they are compared.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Known(std::collections::BTreeSet<String>);

/// (Letters that only look like others count as those.)
fn plain(text: &str) -> String {
    crate::stores::looks(text).replace(' ', "")
}

impl Known {
    fn add<'a>(&mut self, names: impl Iterator<Item = &'a str>) {
        self.0.extend(names.map(plain));
        self.0.remove("");
    }

    /// Those that came with this version.
    pub fn bundled() -> &'static Known {
        static BUNDLED: std::sync::OnceLock<Known> = std::sync::OnceLock::new();
        BUNDLED.get_or_init(|| {
            let mut known = Known::default();
            known.add(bundled().iter().flat_map(|recipe| [recipe.id.as_str(), &recipe.name]));
            known
        })
    }

    /// Those and the ones shared since, as far as the list of them is at hand. `ask`: it is
    /// fetched for this where it is not.
    pub(crate) fn now(http: &dyn Http, ask: bool) -> std::sync::Arc<Known> {
        use std::sync::{Arc, Mutex};
        type Last = Option<(String, Arc<Known>)>;
        static LAST: Mutex<Last> = Mutex::new(None);
        let had = || [SHARED, SHARED_BEFORE].iter().find_map(|at| http.kept(at));
        let text = match ask {
            true => crate::moved::get(http, SHARED).ok().or_else(had),
            false => had(),
        }
        .unwrap_or_default();
        // (Read once for each list there is, since it is asked of at every search.)
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, known)) = last.as_ref().filter(|(of, _)| *of == text) {
            return known.clone();
        }
        let mut known = Known::bundled().clone();
        // (Also those only a newer version can use: the name is taken all the same.)
        let shared = serde_json::from_str::<serde_json::Value>(&text).unwrap_or_default();
        let shared = shared["recipes"].as_array().into_iter().flatten();
        known.add(shared.flat_map(|entry| [&entry["id"], &entry["name"]]).filter_map(|name| name.as_str()));
        let known = Arc::new(known);
        *last = Some((text, known.clone()));
        known
    }

    fn has(&self, recipe: &Recipe) -> bool {
        self.0.contains(&plain(&recipe.id)) || self.0.contains(&plain(&recipe.name))
    }
}

/// May somebody else's recipe name this host? A website's name does not end in a number,
/// and is not on the person's own network: what a recipe finds goes into the next
/// address it asks, so one that could read the router could also send away what it read.
fn is_website(host: &str) -> bool {
    let last = host.trim_end_matches('.').rsplit('.').next().unwrap_or("");
    let at_home = || crate::http::is_local(host) || crate::http::is_local(&format!("x.{host}"));
    last.chars().any(|c| c.is_ascii_alphabetic()) && !last.starts_with("0x") && !at_home()
}

/// The host GitHub's questions are asked at. The person's sign-in goes with whatever is
/// asked there, so somebody else's recipe never asks anything of it.
fn signed_in_host() -> Option<String> {
    host_of(&format!("{}/", crate::http::github_api().trim_end_matches('/')))
}

/// May this address be asked for something a stranger's list or recipe names? A website
/// over https, and not the place the person is signed in to. (It is the address that is
/// looked at, and not the hosts a recipe names: a host stands for the names under it too,
/// `github.com` for `api.github.com`.)
pub(crate) fn on_a_website(url: &str) -> bool {
    host_of(url).is_some_and(|host| is_website(&host) && signed_in_host().as_ref() != Some(&host))
}

/// How long everything a recipe asks may take together.
const FOLLOWED_WITHIN: std::time::Duration = std::time::Duration::from_secs(90);

/// The connection a recipe from somebody else's list is followed over: to websites only,
/// wherever they lead on to, and not for ever.
pub(crate) struct Outside<'a> {
    http: &'a dyn Http,
    until: std::time::Instant,
    old: std::sync::atomic::AtomicBool,
}

impl<'a> Outside<'a> {
    pub(crate) fn new(http: &'a dyn Http) -> Outside<'a> {
        Outside { http, until: std::time::Instant::now() + FOLLOWED_WITHIN, old: Default::default() }
    }

    /// Did a website not answer, so that what it said before was gone by?
    pub(crate) fn gave_an_old_answer(&self) -> bool {
        self.old.load(std::sync::atomic::Ordering::Relaxed)
    }

    fn note(&self, asked: &str) {
        self.old.fetch_or(self.http.stale(asked), std::sync::atomic::Ordering::Relaxed);
    }

    fn in_time(&self) -> crate::error::Result<()> {
        match std::time::Instant::now() < self.until {
            true => Ok(()),
            false => Err(crate::error::Error::Network("Its website takes too long to answer. Try again later.".into())),
        }
    }
}

impl Http for Outside<'_> {
    fn get(&self, url: &str) -> crate::error::Result<String> {
        self.in_time()?;
        let (text, _) = self.http.get_only(url, &on_a_website)?;
        self.note(&crate::http::only(url));
        Ok(text)
    }

    fn lands_at(&self, url: &str) -> crate::error::Result<String> {
        self.in_time()?;
        let landed = self.http.lands_only(url, &on_a_website)?;
        self.note(&crate::http::only_lands_at(url));
        Ok(landed)
    }

    fn download(
        &self,
        url: &str,
        _: &std::path::Path,
        _: &mut dyn FnMut(u64, Option<u64>) -> bool,
    ) -> crate::error::Result<String> {
        // (Following a recipe downloads nothing: what it found is installed like any file.)
        Err(crate::error::Error::Unsupported(format!("cannot download {url}"))) // (not shown)
    }
}

/// The connection a plugin's own lists are read over: to websites only, wherever they lead
/// on to. (What is kept of them is kept apart from what came from anywhere.)
pub(crate) struct Websites(pub std::sync::Arc<dyn Http>);

impl Http for Websites {
    fn get(&self, url: &str) -> crate::error::Result<String> {
        Ok(self.0.get_only(url, &on_a_website)?.0)
    }

    fn lands_at(&self, url: &str) -> crate::error::Result<String> {
        self.0.lands_only(url, &on_a_website)
    }

    // (Asked that way itself, it is as careful as both want.)
    fn get_only(&self, url: &str, fits: &dyn Fn(&str) -> bool) -> crate::error::Result<(String, String)> {
        self.0.get_only(url, &|url| on_a_website(url) && fits(url))
    }

    fn lands_only(&self, url: &str, fits: &dyn Fn(&str) -> bool) -> crate::error::Result<String> {
        self.0.lands_only(url, &|url| on_a_website(url) && fits(url))
    }

    fn get_only_now(&self, url: &str, fits: &dyn Fn(&str) -> bool, max: u64) -> crate::error::Result<Vec<u8>> {
        self.0.get_only_now(url, &|url| on_a_website(url) && fits(url), max)
    }

    fn get_if_changed(
        &self,
        url: &str,
        _: Option<&str>,
        _: Option<&str>,
        max: u64,
    ) -> crate::error::Result<Option<crate::http::Changed>> {
        let bytes = self.0.get_only_now(url, &on_a_website, max)?;
        Ok(Some(crate::http::Changed { bytes, ..Default::default() }))
    }

    fn kept(&self, url: &str) -> Option<String> {
        // (Where it was is the first line.)
        Some(self.0.kept(&crate::http::only(url))?.split_once('\n')?.1.to_string())
    }

    fn stale(&self, url: &str) -> bool {
        self.0.stale(&crate::http::only(url))
    }

    fn fresh(&self, url: &str) -> bool {
        self.0.fresh(&crate::http::only(url))
    }

    /// (For the lists of an Android repository: the largest there is, F-Droid's own, is
    /// about 50 MB.)
    fn download(
        &self,
        url: &str,
        dest: &std::path::Path,
        progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
    ) -> crate::error::Result<String> {
        use sha2::Digest;
        let bytes = self.0.get_only_now(url, &on_a_website, 128 << 20)?;
        if !progress(bytes.len() as u64, Some(bytes.len() as u64)) {
            return Err(crate::error::Error::Cancelled);
        }
        std::fs::write(dest, &bytes)?;
        Ok(crate::http::hex(&sha2::Sha256::digest(&bytes)))
    }
}

impl Recipe {
    /// Why this recipe, on somebody else's list, is left out. `None`: it can be used.
    pub fn left_out(&self, known: &Known) -> Option<LeftOut> {
        if self.problem().is_some() {
            return Some(LeftOut::Unreadable);
        }
        let asked = signed_in_host();
        if !self.hosts.iter().all(|host| is_website(host) && asked.as_deref() != Some(host.as_str())) {
            return Some(LeftOut::Network);
        }
        known.has(self).then_some(LeftOut::FalseName)
    }

    /// The files it lists, as far as their names are known without asking anybody, and
    /// whether that is all of them.
    pub fn known_names(&self) -> (Vec<String>, bool) {
        let names: Vec<Option<String>> = self
            .files
            .iter()
            .map(|file| match (&file.name, &file.url) {
                (Some(name), _) => Some(with_version(name, Some("1.0"))),
                (None, Where::Fixed(url)) => {
                    let path = url.split(['?', '#']).next().unwrap_or("");
                    Some(with_version(path.rsplit('/').next().unwrap_or(""), Some("1.0")))
                }
                (None, Where::Found(_)) => None,
            })
            .collect();
        let all = names.iter().all(Option::is_some);
        (names.into_iter().flatten().collect(), all)
    }
}

/// Is this text a list of recipes?
pub fn is_shelf(text: &str) -> bool {
    // (A list of apps may say that it has no recipes.)
    serde_json::from_str::<serde_json::Value>(text).is_ok_and(|file| {
        file["recipes"].as_array().is_some_and(|recipes| !recipes.is_empty() || !file["apps"].is_array())
    })
}

/// The recipes on somebody else's list that can be used, and the others by name.
pub type FromOutside = (Vec<Recipe>, Vec<(String, LeftOut)>);

/// The most recipes somebody else's list may have. Each is looked at with care, which
/// for tens of thousands would keep a small device busy.
pub const MOST: usize = 1000;

/// Somebody else's list of recipes: those that can be used, and the others by name with
/// the reason. What a recipe says of a package's software source is not taken from it, so
/// that the person is asked when such a package is installed. `None`: it is no list, or
/// one of more than [`MOST`].
pub fn from_outside(text: &str, known: &Known) -> Option<FromOutside> {
    let entries = crate::published::entries(text, "recipes").filter(|entries| entries.len() <= MOST)?;
    // One without an id can't be told from any other.
    let nameless = |entry: &&serde_json::Value| entry["id"].as_str().is_none();
    let nameless: Vec<(String, LeftOut)> = (entries.iter().filter(nameless))
        .map(|entry| (entry["name"].as_str().unwrap_or("?").to_string(), LeftOut::Unreadable))
        .collect();
    let read = |entry: serde_json::Value| serde_json::from_value::<Recipe>(entry).ok();
    let mut found = crate::published::choose(entries, crate::published::VERSION, |entry| {
        read(entry).filter(|recipe| recipe.problem().is_none())
    });
    let mut out: Vec<(String, LeftOut)> =
        found.unreadable.into_iter().chain(found.left_out).map(|id| (id, LeftOut::Unreadable)).collect();
    out.extend(nameless);
    found.chosen.retain(|recipe| match recipe.left_out(known) {
        Some(why) => {
            out.push((recipe.name.clone(), why));
            false
        }
        None => true,
    });
    found.chosen.iter_mut().flat_map(|recipe| &mut recipe.files).for_each(|file| file.adds_source = None);
    Some((found.chosen, out))
}

/// A list of recipes as it is published or bundled.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct Shelf {
    #[serde(default = "first_format")]
    pub format: u32,
    #[serde(default)]
    pub recipes: Vec<serde_json::Value>,
}

/// The usable recipes in a published list, for this version of Crumpet Fetch. One that
/// is broken, or written in a newer form than this copy reads, is left out and the
/// rest still count. `None` when the text is not such a list at all.
pub fn shelf(text: &str) -> Option<Vec<Recipe>> {
    listed(text, crate::published::VERSION).map(|listed| listed.chosen)
}

/// A published list as a copy of `version` reads it: for each id the newest entry
/// for that version it can use, and which ids it cannot (see
/// [`crate::published::choose`]).
pub fn listed(text: &str, version: &str) -> Option<crate::published::Chosen<Recipe>> {
    let entries = crate::published::entries(text, "recipes")?;
    Some(crate::published::choose(entries, version, |entry| {
        serde_json::from_value::<Recipe>(entry).ok().filter(|recipe| recipe.problem().is_none())
    }))
}

/// What is wrong with a published list as a copy of `version` would read it: for
/// the checks where it is published (see [`crate::published::problems`]).
pub fn list_problems(text: &str, version: &str) -> Vec<String> {
    crate::published::problems(text, "recipes", version, |entry| {
        match serde_json::from_value::<Recipe>(entry.clone()) {
            Err(e) => Some(format!("it is not a recipe: {e}")),
            Ok(recipe) => recipe.problem(),
        }
    })
}

/// Where a shared recipe can be read, as it is written, on GitHub: so that anyone can
/// see exactly what it fetches and from where. `None` for a recipe that is not
/// among the shared ones as this version knows them (one of the person's own). A page
/// asks `Catalog::recipe_page` instead, which knows which recipe is in use.
/// [Its place in the repository, `recipes/<id>.json` on `main`, as found on
/// 2026-12-13; the shared list says no place of its own.]
pub fn page_of(id: &str) -> Option<String> {
    (valid_id(id) && bundled().iter().any(|recipe| recipe.id == id)).then(|| shared_page(id))
}

/// Could this recipe have a file for this device, going by what came with this version?
/// Asked before one is suggested unasked: Steam's led a phone's list of launchers, and
/// its page had nothing for a phone. The recipes for phones are named for them
/// ("firefox-android"); of the others, one all of whose files say in their names that
/// they are for something else (only a `.deb`, on Arch) has nothing here. One not known
/// to this version may have something.
pub fn made_for(id: &str, platform: &crate::platform::Platform) -> bool {
    static BUNDLED: std::sync::OnceLock<Vec<Recipe>> = std::sync::OnceLock::new();
    let Some(recipe) = BUNDLED.get_or_init(bundled).iter().find(|recipe| recipe.id == id) else { return true };
    let phones = id.ends_with("-android"); // (not shown)
    if phones != (platform.os == crate::platform::Os::Android) {
        return false;
    }
    recipe.files.iter().any(|file| {
        let name = match (&file.name, &file.url) {
            (Some(name), _) => name.as_str(),
            (None, Where::Fixed(url)) => url.rsplit('/').next().unwrap_or(""),
            (None, Where::Found(_)) => return true,
        };
        crate::asset::classify(&name.replace("{version}", "1.0"))
            .is_none_or(|info| crate::compat::evaluate(&info, platform).usable())
    })
}

/// The page of a recipe that is known to be shared.
pub(crate) fn shared_page(id: &str) -> String {
    format!("https://github.com/OnCrumpet/Crumpet-Fetch-Recipes/blob/main/recipes/{id}.json")
}

/// The recipes that came with this version of Crumpet Market: the shared list as it stood when
/// it was built, for a first start with no internet.
pub fn bundled() -> Vec<Recipe> {
    shelf(include_str!("../data/recipes.json")).unwrap_or_default()
}

/// The published list, with every bundled recipe it does not have added after it.
/// A recipe written after the list was last published, and shipped in this Crumpet Market,
/// would otherwise be hidden from everyone until the list caught up. A published
/// recipe wins over a bundled one of the same id, since it is the newer word. One
/// taken off the list on purpose comes back from the bundle until the next Crumpet Market.
pub fn with_bundled(published: Vec<Recipe>) -> Vec<Recipe> {
    with_bundled_but(published, &[])
}

/// The same, leaving out the bundled copies of `left_out`: ids the list has entries
/// for, none of them for this version, so that this copy does not offer them.
pub fn with_bundled_but(published: Vec<Recipe>, left_out: &[String]) -> Vec<Recipe> {
    let mut all = published;
    let missing: Vec<Recipe> = bundled()
        .into_iter()
        .filter(|one| !all.iter().any(|had| had.id == one.id) && !left_out.contains(&one.id))
        .collect();
    all.extend(missing);
    all
}

/// One recipe from its file. The file's name must be the recipe's id, or, for another
/// copy of it for other versions of Crumpet Fetch, the id, `@` and a word of letters,
/// digits, dots and hyphens: `google-chrome@0.11.json`.
pub fn read_file(path: &std::path::Path) -> std::result::Result<Recipe, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("it could not be read ({e})"))?;
    let recipe: Recipe = serde_json::from_str(&text).map_err(|e| format!("it is not a recipe: {e}"))?;
    if let Some(problem) = recipe.problem() {
        return Err(problem);
    }
    let stem = path.file_stem().and_then(|stem| stem.to_str()).unwrap_or("");
    let (named, word) = stem.split_once('@').unwrap_or((stem, "x"));
    let word_fits = !word.is_empty() && word.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'));
    if named != recipe.id || !word_fits {
        return Err(format!("it should be named {}.json, after its id", recipe.id));
    }
    Ok(recipe)
}

/// The recipes in a folder, by id, with the files that are not usable recipes and why.
pub fn read_folder(folder: &std::path::Path) -> (Vec<Recipe>, Vec<(std::path::PathBuf, String)>) {
    let mut paths: Vec<_> = std::fs::read_dir(folder)
        .map(|entries| entries.flatten().map(|entry| entry.path()).collect())
        .unwrap_or_default();
    paths.retain(|path: &std::path::PathBuf| path.extension().is_some_and(|ext| ext == "json") && path.is_file());
    paths.sort();
    let (mut good, mut bad) = (Vec::new(), Vec::new());
    for path in paths {
        match read_file(&path) {
            Ok(recipe) => good.push(recipe),
            Err(why) => bad.push((path, why)),
        }
    }
    (good, bad)
}

/// Recipes as the one list that is published.
pub fn as_shelf(recipes: &[Recipe]) -> String {
    let shelf = Shelf {
        // In the form this copy reads, where an entry may be one of several copies
        // of a recipe. What releases before 0.11 read is put together where the
        // lists are published, for them alone (see `docs/VERSIONING.md`).
        format: crate::published::LIST_FORMAT,
        recipes: recipes.iter().filter_map(|recipe| serde_json::to_value(recipe).ok()).collect(),
    };
    serde_json::to_string_pretty(&shelf).unwrap_or_default() + "\n"
}

#[cfg(test)]
pub(crate) mod tests;

/// A shared recipe's page is its file on GitHub; one that is not shared has none.
#[test]
fn a_shared_recipe_can_be_read_on_github() {
    assert_eq!(
        page_of("discord").as_deref(),
        Some("https://github.com/OnCrumpet/Crumpet-Fetch-Recipes/blob/main/recipes/discord.json")
    );
    assert_eq!(page_of("my-own-thing"), None);
    assert_eq!(page_of("../x"), None);
}
