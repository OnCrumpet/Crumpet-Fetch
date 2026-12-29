//! The settings Obtainium's users share for getting an Android app from its maker:
//! which project it is in, and which of the project's files is the app.
//! <https://apps.obtainium.imranr.dev>
//!
//! The list is under the GPL: it is read by the device when it is needed, like a
//! website, and no part of it is in Crumpet. Taken from it are the facts: an app's
//! Android name, its project, and what its files are called. The files are read from
//! the project, by the source that reads that host.
//!
//! Left out are entries that take a website's page apart to find a file, games (the list
//! does not say whose they are, and some are ports of games that are sold), apps changed
//! by somebody other than their makers, and parts of Android itself.

use super::hosts::{newest, only, project_at, Hosts};
use super::kept_list::{best, each_file, KeptList, Part};
use super::Source;
use crate::asset::Format;
use crate::error::{Error, Result};
use crate::http::Http;
use crate::model::{AppId, AppSummary, Release, SourceKind};
use crate::platform::{Os, Platform};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const LIST: &str = "https://codeload.github.com/ImranR98/apps.obtainium.imranr.dev/tar.gz/HEAD"; // (not shown)

/// What is kept of an app.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Entry {
    /// Its name to Android ("org.example.lamps").
    package: String,
    name: String,
    author: String,
    about: String,
    categories: Vec<String>,
    icon: String,
    /// Its project's page on a code host.
    project: String,
    /// Ways to know its file among the project's, any of which will do: patterns, each
    /// with whether it says which are *not* the app's. None: any of them.
    files: Vec<(String, bool)>,
    /// The same for its releases, where a project has several apps'.
    releases: Vec<String>,
    /// Its test builds are wanted: there are no others.
    test_builds: bool,
}

#[derive(Deserialize)]
struct Shared {
    /// One way to get the app, or several (a file for each processor, a test build).
    #[serde(default)]
    configs: Vec<Config>,
    config: Option<Config>,
    icon: Option<String>,
    #[serde(default)]
    categories: Vec<String>,
    /// By language.
    #[serde(default)]
    description: serde_json::Map<String, serde_json::Value>,
}

#[derive(Deserialize)]
struct Config {
    id: String,
    url: String,
    #[serde(default)]
    author: String,
    #[serde(default)]
    name: String,
    /// The rest, as JSON in a text.
    #[serde(rename = "additionalSettings")]
    settings: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Settings {
    apk_filter_reg_ex: Option<String>,
    #[serde(rename = "invertAPKFilter")]
    invert_apk_filter: bool,
    filter_release_titles_by_reg_ex: Option<String>,
    include_prereleases: bool,
    track_only: bool,
}

/// Words of an app that somebody other than its maker has changed.
const CHANGED: [&str; 8] = ["revanced", "morphe", "patched", "modded", "unlocked", "magisk", "xposed", "derevanced"]; // (not shown)
/// What Android itself is made of: another one of these is not an app to install.
const OF_ANDROID: [&str; 2] = ["com.android.webview", "com.google.android.gms"]; // (not shown)

/// Read one app, where it is one that can be offered.
fn entry(text: &str) -> Option<Entry> {
    let shared: Shared = serde_json::from_str(text).ok()?;
    if shared.categories.iter().any(|kind| kind == "games") {
        return None;
    }
    let about = shared.description.get("en").and_then(|said| said.as_str()).unwrap_or_default().to_string();
    if CHANGED.iter().any(|word| about.to_lowercase().contains(word)) {
        return None;
    }
    let mut found: Option<Entry> = None;
    for config in shared.configs.iter().chain(&shared.config) {
        let settings: Settings = match config.settings.as_deref().filter(|said| !said.trim().is_empty()) {
            Some(said) => serde_json::from_str(said).ok()?,
            None => Settings::default(),
        };
        let told = [&config.id, &config.url, &config.author, &config.name].map(|t| t.to_lowercase());
        // (One way to it may be somebody's changed copy, and another its maker's own.)
        if CHANGED.iter().any(|word| told.iter().any(|text| text.contains(word))) {
            continue;
        }
        let Some(project) = project_at(&config.url).filter(|_| !settings.track_only) else { continue };
        let package =
            crate::model::valid_key(SourceKind::Obtainium, &config.id) && !OF_ANDROID.contains(&config.id.as_str());
        if !package {
            continue;
        }
        // (A pattern that cannot be used here says something nobody can go by.)
        let pattern = |said: Option<String>| -> Option<String> {
            let said = said.unwrap_or_default();
            (said.is_empty() || regex::Regex::new(&said).is_ok()).then_some(said)
        };
        let (Some(file), Some(title)) =
            (pattern(settings.apk_filter_reg_ex), pattern(settings.filter_release_titles_by_reg_ex))
        else {
            continue;
        };
        let project = crate::model::source_page(&project, "")?;
        let entry = found.get_or_insert_with(|| Entry {
            package: config.id.clone(),
            name: config.name.trim().to_string(),
            author: config.author.trim().to_string(),
            about: super::kept_list::one_line(&about),
            categories: shared.categories.clone(),
            icon: shared
                .icon
                .clone()
                .filter(|url| url.starts_with("https://") && url.ends_with(".png"))
                .unwrap_or_default(),
            project: project.clone(),
            test_builds: settings.include_prereleases,
            ..Entry::default()
        });
        // Another way to the same app, by its first: a second app beside it, or another
        // channel of the same one, is not mixed in.
        if entry.package != config.id || entry.project != project || entry.test_builds != settings.include_prereleases {
            continue;
        }
        entry.files.push((file, settings.invert_apk_filter));
        entry.releases.push(title);
    }
    found.filter(|entry| !entry.name.is_empty()).map(|mut entry| {
        // One way that takes any makes the others say nothing.
        if entry.files.iter().any(|(pattern, _)| pattern.is_empty()) {
            entry.files.clear();
        }
        if entry.releases.iter().any(String::is_empty) {
            entry.releases.clear();
        }
        entry.releases.dedup();
        entry
    })
}

fn read(_: &str, fetched: &Path) -> Result<Vec<Entry>> {
    let mut found: Vec<Entry> = Vec::new();
    each_file(fetched, &|path| path.starts_with("public/data/apps/") && path.ends_with(".json"), &mut |_, text| {
        found.extend(entry(text));
    })?;
    // A project that is listed for the apps of many makers is somebody's collection of
    // other people's.
    let many = |project: &str| found.iter().filter(|entry| entry.project == project).count() > 4;
    let kept = found.iter().filter(|entry| !many(&entry.project)).cloned().collect();
    Ok(kept)
}

impl Entry {
    fn is_its_file(&self, name: &str) -> bool {
        let is_apk = [".apk", ".apks", ".xapk", ".apkm"].iter().any(|ending| name.to_lowercase().ends_with(ending)); // (not shown)
        is_apk
            && (self.files.is_empty()
                || self.files.iter().any(|(pattern, inverted)| {
                    regex::Regex::new(pattern).is_ok_and(|pattern| pattern.is_match(name) != *inverted)
                }))
    }

    /// By what its project calls the release.
    fn is_its_release(&self, title: &str) -> bool {
        self.releases.is_empty()
            || self.releases.iter().any(|said| regex::Regex::new(said).is_ok_and(|pattern| pattern.is_match(title)))
    }

    fn summary(&self) -> AppSummary {
        let mut app = AppSummary::new(AppId::new(SourceKind::Obtainium, self.package.clone()), self.name.clone());
        app.author = self.author.clone();
        app.summary = self.about.clone();
        app.homepage = self.project.clone();
        app.icon_url = Some(self.icon.clone()).filter(|icon| !icon.is_empty());
        crate::categories::map::file(&mut app, self.categories.iter().map(|kind| filed(kind)));
        app.restricted = crate::parental::speaks_of_adult_things([self.name.as_str(), self.about.as_str()]);
        app
    }
}

/// The kind of app each of the list's own kinds is here.
fn filed(kind: &str) -> crate::categories::map::Filed {
    let category = match kind {
        "video_player" | "video_streaming" => "video",
        "music" | "recorder" => "music",
        "messaging" | "email_clients" | "dialer" => "chat",
        "browser" => "browsers",
        "document_and_pdf_viewer" | "notes" | "calendar" | "text_editors" | "finance" => "office",
        "image_manipulation" | "image_viewer_and_gallery" | "camera" => "graphics",
        "science_and_education" => "learning",
        "utilities" | "system" | "file_manager" | "synchronisation" | "password_and_authentication" | "keyboard" => {
            "utilities"
        }
        _ => return Default::default(),
    };
    crate::categories::map::Filed { category: Some(category), game: None }
}

pub struct Obtainium {
    list: KeptList<Entry>,
    hosts: Hosts,
}

impl Obtainium {
    pub fn new(http: Arc<dyn Http>, dir: PathBuf, hosts: Hosts) -> Obtainium {
        let part = Part { name: "obtainium", url: LIST.to_string() }; // (not shown)
        Obtainium { list: KeptList::new(http, dir, vec![part], read), hosts }
    }

    fn entry(&self, key: &str) -> Result<Entry> {
        let all = self.list.all()?;
        all.iter()
            .find(|entry| entry.package == key)
            .cloned()
            .ok_or_else(|| Error::NotFound(format!("Obtainium's list has nothing called \"{key}\".")))
    }

    fn project(&self, key: &str) -> Result<AppId> {
        let project = self.entry(key)?.project;
        project_at(&project).ok_or(Error::NotFound(project))
    }
}

impl Source for Obtainium {
    fn kind(&self) -> SourceKind {
        SourceKind::Obtainium
    }

    /// (Not on a Linux that runs Android apps: what is offered there is told by its
    /// processor and its checksum before it is shown, and this list has neither.)
    fn available_on(&self, platform: &Platform) -> bool {
        platform.os == Os::Android
    }

    fn search(&self, query: &str, limit: usize) -> Result<Vec<AppSummary>> {
        self.search_in_full(query, limit).map(|(hits, _)| hits)
    }

    fn search_in_full(&self, query: &str, limit: usize) -> Result<(Vec<AppSummary>, bool)> {
        let Some(all) = self.list.at_hand() else { return Ok((Vec::new(), false)) };
        let hits = best(&all, query, limit, |entry| (&entry.name, "", &entry.about, 0));
        Ok((hits.into_iter().map(Entry::summary).collect(), self.list.is_whole()))
    }

    fn warm_up(&self) {
        let _ = self.list.all();
    }

    fn ready(&self) -> bool {
        self.list.is_read()
    }

    /// Each entry is a way to an APK that somebody uses.
    fn search_hits_are_final(&self) -> Option<&'static str> {
        Some(Format::Apk.label())
    }

    fn summary(&self, key: &str) -> Result<AppSummary> {
        self.entry(key).map(|entry| entry.summary())
    }

    fn about(&self, key: &str) -> Result<Option<String>> {
        self.hosts.about(&self.project(key)?)
    }

    fn file_address(&self, key: &str, path: &str) -> Option<String> {
        self.hosts.file_address(&self.project(key).ok()?, path)
    }

    fn versions(&self, keys: &[String]) -> Vec<(String, String)> {
        keys.iter().filter_map(|key| Some((key.clone(), newest(&self.releases(key).ok()?)?))).collect()
    }

    fn releases(&self, key: &str) -> Result<Vec<Release>> {
        let (entry, project) = (self.entry(key)?, self.project(key)?);
        let releases = self.hosts.releases(&project)?;
        // (The names are asked for only where they say something, and of all of them: a
        // host gives as many names as there are releases in hand.)
        let mut mine: Vec<Release> = match entry.releases.is_empty() {
            true => releases,
            false => {
                let titles = self.hosts.titles(&project, &releases)?;
                let named = releases.into_iter().zip(titles);
                named.filter(|(_, title)| entry.is_its_release(title)).map(|(release, _)| release).collect()
            }
        };
        mine.retain(|release| entry.test_builds || !release.prerelease);
        Ok(only(mine, |name| entry.is_its_file(name)))
    }
}

#[cfg(test)]
mod tests;
