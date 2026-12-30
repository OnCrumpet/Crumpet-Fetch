//! GNOME's own site for extensions (extensions.gnome.org).
//!
//! Endpoints used, those that its own pages and GNOME Shell ask, with no sign-in
//! \[seen on 2026-12-29\]:
//! * `GET /extension-query/?search=...&sort=...&n_per_page=...&shell_version=...`, 25 at most.
//! * `GET /extension-info/?uuid=...`: one, with its version for each version of the shell.

use super::{some, Entry, Listed};
use crate::addons::apps::{Key, Site};
use crate::error::{Error, Result};
use crate::http::{url_encode, Http};
use serde::Deserialize;
use std::collections::HashMap;

const SITE: &str = "https://extensions.gnome.org"; // (not shown)
const MOST: usize = 25;

#[derive(Deserialize)]
struct Found {
    extensions: Vec<serde_json::Value>,
}

#[derive(Deserialize)]
struct One {
    uuid: String,
    name: String,
    pk: u64,
    #[serde(default, deserialize_with = "crate::source::or_nothing")]
    creator: String,
    #[serde(default, deserialize_with = "crate::source::or_nothing")]
    description: String,
    icon: Option<String>,
    screenshot: Option<String>,
    downloads: Option<u64>,
    url: Option<String>,
    #[serde(default)]
    shell_version_map: HashMap<String, Version>,
}

#[derive(Deserialize)]
struct Version {
    version: u64,
}

impl One {
    fn entry(self, shell: Option<&str>) -> Option<Entry> {
        let number = self.pk.to_string();
        let key = Key { site: Site::Gnome, whose: &number, name: &self.uuid }.id();
        let mut entry = Entry::new(&Key::read(&key.key)?, &self.name);
        entry.version = shell.and_then(|shell| self.shell_version_map.get(shell)).map(|own| own.version.to_string());
        entry.app.author = self.creator;
        entry.app.summary = self.description.lines().next().unwrap_or_default().trim().to_string();
        entry.app.downloads = self.downloads;
        // (`/static/images/plugin.png` stands for "has none".)
        let own = |path: Option<String>| path.filter(|path| path.starts_with("/extension-data/")); // (not shown)
        entry.app.icon_url = own(self.icon).map(|path| format!("{SITE}{path}"));
        entry.pictures = own(self.screenshot).map(|path| format!("{SITE}{path}")).into_iter().collect();
        entry.app.links = self.url.filter(|url| super::https(url)).map(|url| ("website", url)).into_iter().collect(); // (not shown)
        entry.about = some(Some(self.description));
        Some(entry)
    }
}

/// What is found, and whether the page was full: then another may follow.
fn ask(http: &dyn Http, what: &str, shell: Option<&str>) -> Result<(Vec<Entry>, bool)> {
    let shell_too = shell.map(|shell| format!("&shell_version={shell}")).unwrap_or_default();
    let found: Found = serde_json::from_str(&http.get(&format!("{SITE}/extension-query/?{what}{shell_too}"))?)?;
    let full = found.extensions.len() >= MOST;
    let read = found.extensions.into_iter().filter_map(|one| serde_json::from_value::<One>(one).ok()?.entry(shell));
    Ok((read.collect(), full))
}

pub(super) fn most_used(http: &dyn Http, shell: Option<&str>, limit: usize) -> Result<Listed> {
    let mut all = Vec::new();
    let (mut whole, mut more) = (true, false);
    for page in 1..=limit.div_ceil(MOST) {
        match ask(http, &format!("sort=downloads&n_per_page={MOST}&page={page}"), shell) {
            Ok((some, full)) => {
                all.extend(some);
                more = full;
            }
            // (The page after the last is a 404.)
            Err(Error::NotFound(_)) if page > 1 => more = false,
            // (What was found so far is better than nothing.)
            Err(_) if page > 1 => (whole, more) = (false, false),
            Err(e) => return Err(e),
        }
        if !more {
            break;
        }
    }
    let mut seen = std::collections::HashSet::new();
    all.retain(|entry: &Entry| seen.insert(entry.app.id.clone()));
    Ok(Listed { all, whole, more })
}

pub(super) fn search(http: &dyn Http, typed: &str, shell: Option<&str>) -> Result<Vec<Entry>> {
    ask(http, &format!("search={}&n_per_page={MOST}", url_encode(typed)), shell).map(|(all, _)| all)
}

pub(super) fn one(http: &dyn Http, key: &Key, shell: Option<&str>) -> Result<Entry> {
    let one: One = serde_json::from_str(&http.get(&format!("{SITE}/extension-info/?uuid={}", url_encode(key.name)))?)?;
    one.entry(shell).filter(|entry| entry.app.id == key.id()).ok_or_else(|| super::nothing_there(&key.id().key))
}

/// "GNOME Shell 48.2" as the site counts it: "48". (Before 40 the second number counts too.)
pub(super) fn version_of(said: &str) -> Option<String> {
    let version = said.split_whitespace().last()?;
    let mut parts = version.split('.');
    let major: u32 = parts.next()?.parse().ok()?;
    match major {
        40.. => Some(major.to_string()),
        _ => Some(format!("{major}.{}", parts.next()?.parse::<u32>().ok()?)),
    }
}

/// The version of the shell, where this session is one of GNOME's.
pub(super) fn session_version() -> Option<String> {
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default(); // (not shown)
    if !desktop.split(':').any(|one| one.eq_ignore_ascii_case("gnome")) {
        return None;
    }
    let said = std::process::Command::new("gnome-shell").arg("--version").output().ok()?;
    version_of(&String::from_utf8_lossy(&said.stdout))
}
