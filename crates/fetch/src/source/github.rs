//! GitHub Releases, through the public REST API.
//!
//! Endpoints used (all documented at <https://docs.github.com/en/rest>):
//! * `GET /search/repositories?q=...`
//! * `GET /repos/{owner}/{repo}`
//! * `GET /repos/{owner}/{repo}/releases?per_page=N`
//! * `GET /repos/{owner}/{repo}/readme` (for its `download_url`)

use super::Source;
use crate::error::{Error, Result};
use crate::http::{url_encode, Http};
use crate::model::{AppId, AppSummary, Asset, Release, SourceKind};
use crate::platform::Platform;
use serde::Deserialize;
use std::sync::Arc;

/// How many releases to look back through for one that has a file for this machine.
/// Some projects publish each platform as its own release.
const RELEASES_PER_APP: usize = 6;

const RAW_HOST: &str = "https://raw.githubusercontent.com/";

pub struct GitHub {
    http: Arc<dyn Http>,
    api: String,
    /// Whether it has its topics' lists for the end of the home page (not the
    /// demo's made-up GitHub, which has no such searches).
    lists: bool,
}

impl GitHub {
    pub fn new(http: Arc<dyn Http>) -> GitHub {
        GitHub::with_api(http, &crate::http::github_api())
    }

    /// Talk to a different API host (GitHub Enterprise, a test server).
    pub fn with_api(http: Arc<dyn Http>, api: &str) -> GitHub {
        GitHub { http, api: api.trim_end_matches('/').to_string(), lists: true }
    }

    /// The same, without lists for the end of the home page.
    pub fn without_lists(mut self) -> GitHub {
        self.lists = false;
        self
    }
}

#[derive(Deserialize)]
struct SearchResponse {
    #[serde(deserialize_with = "super::each")]
    items: Vec<Repo>,
}

#[derive(Deserialize)]
struct Repo {
    name: String,
    full_name: String,
    owner: Owner,
    description: Option<String>,
    html_url: String,
    #[serde(default)]
    stargazers_count: u64,
    license: Option<License>,
    /// The owner has marked the project as no longer maintained.
    #[serde(default)]
    archived: bool,
    /// What the owner files it under: "terminal", "syntax-highlighting".
    #[serde(default)]
    topics: Vec<String>,
    /// The project's own website, where its owner names one
    /// (`https://heroicgameslauncher.com`).
    #[serde(default)]
    homepage: Option<String>,
}

/// Topics that say nothing of what a project is for: the language it is written
/// in, an event it took part in.
const EMPTY_TOPICS: [&str; 22] = [
    "hacktoberfest",
    "rust",
    "python",
    "go",
    "golang",
    "javascript",
    "typescript",
    "cpp",
    "c",
    "java",
    "kotlin", // (not shown)
    "electron",
    "qt",
    "gtk",
    "linux",
    "windows",
    "macos",
    "android",
    "awesome",
    "open-source",
    "opensource",
    "app", // (not shown)
];

fn telling_topics(topics: Vec<String>) -> Vec<String> {
    topics.into_iter().filter(|topic| !EMPTY_TOPICS.contains(&topic.as_str())).collect()
}

#[derive(Deserialize)]
struct Owner {
    login: String,
}

#[derive(Deserialize)]
struct License {
    spdx_id: Option<String>,
}

#[derive(Deserialize)]
struct ApiRelease {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    published_at: Option<String>,
    body: Option<String>,
    #[serde(default)]
    assets: Vec<ApiAsset>,
}

#[derive(Deserialize)]
struct ApiAsset {
    name: String,
    #[serde(default)]
    size: u64,
    browser_download_url: String,
    /// `sha256:...`; present on assets uploaded since mid-2025.
    digest: Option<String>,
    /// How many times the file was downloaded.
    download_count: Option<u64>,
}

impl From<Repo> for AppSummary {
    fn from(r: Repo) -> AppSummary {
        // Its topics, where one plainly names a kind of app ("video-player").
        let filed: Vec<_> = r.topics.iter().map(|topic| crate::categories::map::word(topic)).collect();
        let mut app = AppSummary {
            id: AppId::new(SourceKind::GitHub, r.full_name),
            name: r.name,
            author: r.owner.login,
            summary: r.description.unwrap_or_default(),
            popularity: Some(r.stargazers_count),
            homepage: r.html_url,
            license: r.license.and_then(|l| l.spdx_id).filter(|id| id != "NOASSERTION"),
            categories: Vec::new(),
            game_kind: None,
            version: None,
            install_label: None,
            warning: r.archived.then(|| "Its owner has archived this project: it is no longer maintained.".to_string()),
            origin: None,
            installed_version: None,
            installed_size: None,
            // Its own website, which ties it to a catalog's entry for it (see
            // `merge::same_project`).
            links: r
                .homepage
                .filter(|url| url.starts_with("https://") && url.len() < 400 && !url.chars().any(char::is_whitespace))
                .map(|url| vec![("website", url)]) // (not shown)
                .unwrap_or_default(),
            agreements: Vec::new(),
            rating: None,
            icon_url: None,
            downloads: None,
            verified: false,
            momentum: None,
            price: None,
            discount: None,
            controls: Default::default(),
            adult: false,
            min_age: None,
            restricted: false,
            space: None,
            also_needs: None,
            cloud_saves: false,
            through_proton: false,
            beside: None,
        };
        crate::categories::map::file(&mut app, filed);
        app
    }
}

#[derive(Deserialize)]
struct Readme {
    download_url: Option<String>,
}

fn valid_key(key: &str) -> bool {
    crate::model::valid_key(SourceKind::GitHub, key)
}

/// GitHub's lists for the end of the home page: the most starred projects filed
/// under a topic that plainly names a kind of app (see `categories::map::word`), as
/// "kind/topic". Each project is shown only once a release of it is found to have a
/// file for this device (the catalog checks, a few at a time).
const SHELVES: [(&str, &str); 13] = [
    ("video/video-player", "Popular on GitHub: Video players"),
    ("music/music-player", "Popular on GitHub: Music players"),
    ("utilities/password-manager", "Popular on GitHub: Password managers"),
    ("develop/terminal-emulator", "Popular on GitHub: Terminals"),
    ("graphics/image-editor", "Popular on GitHub: Image editors"),
    ("games/game", "Popular on GitHub: Games"),
    ("develop/code-editor", "Popular on GitHub: Code editors"),
    ("chat/messenger", "Popular on GitHub: Messengers"),
    ("office/note-taking", "Popular on GitHub: Note-taking apps"),
    ("utilities/file-manager", "Popular on GitHub: File managers"),
    ("browsers/browser", "Popular on GitHub: Web browsers"),
    ("reading/rss-reader", "Popular on GitHub: Feed readers"),
    ("develop/game-engine", "Popular on GitHub: Game engines"),
];

/// How many projects a page of one of GitHub's lists holds.
const PER_SHELF: usize = 8;

impl Source for GitHub {
    fn kind(&self) -> SourceKind {
        SourceKind::GitHub
    }

    fn available_on(&self, _platform: &Platform) -> bool {
        true
    }

    fn search(&self, query: &str, limit: usize) -> Result<Vec<AppSummary>> {
        // Forks and archived repos practically never carry the releases people want.
        let q = format!("{query} in:name,description fork:false archived:false"); // (not shown)
        let url = format!("{}/search/repositories?q={}&per_page={}", self.api, url_encode(&q), limit.clamp(1, 100));
        let resp: SearchResponse = serde_json::from_str(&self.http.get(&url)?)?;
        Ok(resp.items.into_iter().map(AppSummary::from).collect())
    }

    fn shelves(&self) -> Vec<crate::shelves::Shelf> {
        if !self.lists {
            return Vec::new();
        }
        SHELVES.iter().map(|(key, title)| crate::shelves::Shelf { key, title, per: PER_SHELF, first: 1 }).collect()
    }

    /// One search, most starred first. Those whose releases were looked at lately
    /// come first: checking them costs nothing. [Run against api.github.com with
    /// `topic:video-player`; a search goes no further than its first thousand.]
    fn shelf(&self, key: &str, page: usize) -> Result<Option<(Vec<AppSummary>, bool)>> {
        let Some(topic) = SHELVES.iter().find(|(k, _)| *k == key).and_then(|(k, _)| k.split('/').nth(1)) else {
            return Ok(None);
        };
        if page * PER_SHELF > 1000 {
            return Ok(None);
        }
        let q = format!("topic:{topic} fork:false archived:false"); // (not shown)
        let url = format!(
            "{}/search/repositories?q={}&sort=stars&order=desc&per_page={PER_SHELF}&page={page}",
            self.api,
            url_encode(&q)
        );
        let resp: SearchResponse = serde_json::from_str(&self.http.get(&url)?)?;
        if resp.items.is_empty() {
            return Ok(None);
        }
        let last = resp.items.len() < PER_SHELF;
        let mut apps: Vec<AppSummary> = resp.items.into_iter().map(AppSummary::from).collect();
        let checked = |app: &AppSummary| {
            self.http.fresh(&format!("{}/repos/{}/releases?per_page={RELEASES_PER_APP}", self.api, app.id.key))
        };
        apps.sort_by_key(|app| !checked(app));
        Ok(Some((apps, last)))
    }

    /// The topics its owner filed it under, without the ones that say nothing.
    fn tags(&self, key: &str) -> Vec<String> {
        if !valid_key(key) {
            return Vec::new();
        }
        let repo = self.http.get(&format!("{}/repos/{key}", self.api)).ok();
        repo.and_then(|text| serde_json::from_str::<Repo>(&text).ok())
            .map(|repo| telling_topics(repo.topics))
            .unwrap_or_default()
    }

    /// Projects filed under the same two topics, most starred first. One search.
    /// Whether each has a file for this device is for the catalog to check.
    /// [Run against api.github.com for sharkdp/bat.]
    fn similar(&self, key: &str, limit: usize) -> Vec<AppSummary> {
        let topics = self.tags(key);
        let plain = |topic: &&String| topic.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
        let asked: Vec<String> = topics.iter().filter(plain).take(2).map(|topic| format!("topic:{topic}")).collect();
        if asked.is_empty() {
            return Vec::new();
        }
        let q = format!("{} fork:false archived:false", asked.join(" ")); // (not shown)
        let url = format!(
            "{}/search/repositories?q={}&sort=stars&order=desc&per_page={}",
            self.api,
            url_encode(&q),
            (limit + 1).clamp(2, 30)
        );
        let found = self.http.get(&url).ok().and_then(|text| serde_json::from_str::<SearchResponse>(&text).ok());
        let mut apps: Vec<AppSummary> =
            found.map(|resp| resp.items.into_iter().map(AppSummary::from).collect()).unwrap_or_default();
        apps.retain(|app| !app.id.key.eq_ignore_ascii_case(key));
        apps.truncate(limit);
        apps
    }

    fn summary(&self, key: &str) -> Result<AppSummary> {
        if !valid_key(key) {
            return Err(Error::NotFound(format!("\"{key}\" is not an owner/repository name")));
        }
        let repo: Repo = serde_json::from_str(&self.http.get(&format!("{}/repos/{key}", self.api))?)?;
        Ok(repo.into())
    }

    fn releases(&self, key: &str) -> Result<Vec<Release>> {
        if !valid_key(key) {
            return Err(Error::NotFound(format!("\"{key}\" is not an owner/repository name")));
        }
        let url = format!("{}/repos/{key}/releases?per_page={RELEASES_PER_APP}", self.api);
        let releases: Vec<ApiRelease> = serde_json::from_str(&self.http.get(&url)?)?;
        Ok(releases
            .into_iter()
            .filter(|r| !r.draft)
            .map(|r| Release {
                // A tag that is a word and no number ("continuous", "nightly",
                // "latest") is a build of whatever is newest, not a release.
                // GitHub's own mark, or a tag that says it is a test build (or has no
                // number at all, like "nightly").
                prerelease: r.prerelease
                    || crate::version::is_prerelease(&r.tag_name)
                    || !r.tag_name.chars().any(|c| c.is_ascii_digit()),
                version: r.tag_name,
                published: r.published_at.unwrap_or_default().chars().take(10).collect(),
                downloads: super::counted(r.assets.iter().map(|a| a.download_count)),
                notes: r.body.unwrap_or_default(),
                assets: r
                    .assets
                    .into_iter()
                    .map(|a| Asset {
                        name: a.name,
                        size: a.size,
                        url: a.browser_download_url,
                        digest: a.digest,
                        info: None,
                        adds_source: None,
                        classic: false,
                    })
                    .collect(),
            })
            .collect())
    }

    fn file_address(&self, key: &str, path: &str) -> Option<String> {
        valid_key(key).then(|| format!("{RAW_HOST}{key}/HEAD/{}", super::path_encode(path)))
    }

    fn about(&self, key: &str) -> Result<Option<String>> {
        if !valid_key(key) {
            return Ok(None);
        }
        let readme: Readme = match self.http.get(&format!("{}/repos/{key}/readme", self.api)) {
            Ok(body) => serde_json::from_str(&body)?,
            // Plenty of projects have no README; that is not a failure.
            Err(Error::NotFound(_)) => return Ok(None),
            Err(e) => return Err(e),
        };
        // The file itself comes from GitHub's raw host and nowhere else, whatever the
        // response says.
        match readme.download_url.filter(|u| u.starts_with(RAW_HOST)) {
            Some(url) => Ok(Some(self.http.get(&url)?)),
            None => Ok(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_validated_before_they_reach_a_url() {
        assert!(valid_key("sharkdp/bat"));
        assert!(valid_key("obsidianmd/obsidian-releases"));
        assert!(!valid_key("bat"));
        assert!(!valid_key("a/b/c"));
        assert!(!valid_key("a/b?per_page=100"));
        assert!(!valid_key("../x"));
    }
}
