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

/// How many where the newest are of more than one program (see `several`): each has only
/// some of them. [Of the thirty newest of Ente's on 2026-12-24, two are of its Auth.]
const RELEASES_OF_SEVERAL: usize = 30;

/// And where the program asked for is not among those: the most GitHub gives at once.
const RELEASES_AT_MOST: usize = 100;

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
pub(super) struct SearchResponse {
    /// How many there are, not only on this page.
    #[serde(default)]
    pub(super) total_count: usize,
    /// GitHub ran out of time: these are only some of what there is.
    #[serde(default)]
    pub(super) incomplete_results: bool,
    #[serde(deserialize_with = "super::each")]
    pub(super) items: Vec<Repo>,
}

#[derive(Deserialize)]
pub(super) struct Repo {
    id: Option<u64>,
    name: String,
    pub(super) full_name: String,
    owner: Owner,
    pub(super) description: Option<String>,
    html_url: String,
    #[serde(default)]
    stargazers_count: u64,
    license: Option<License>,
    /// The owner has marked the project as no longer maintained.
    #[serde(default)]
    archived: bool,
    /// What the owner files it under: "terminal", "syntax-highlighting".
    #[serde(default)]
    pub(super) topics: Vec<String>,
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
    name: Option<String>,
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
        let told = [r.full_name.as_str(), r.description.as_deref().unwrap_or_default()];
        let restricted =
            crate::parental::speaks_of_adult_things(told.into_iter().chain(r.topics.iter().map(String::as_str)));
        let mut app = AppSummary {
            id: AppId::new(SourceKind::GitHub, r.full_name),
            project: r.id,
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
            restricted,
            space: None,
            also_needs: None,
            cloud_saves: false,
            through_proton: false,
            beside: None,
            released: None,
            to_come: false,
            adds_to: None,
            owned: false,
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

/// The project a key is of, and which of its programs, where it says (see `several`).
fn parts(key: &str) -> (&str, Option<&str>) {
    key.split_once('#').map_or((key, None), |(project, program)| (project, Some(program)))
}

/// GitHub's lists for the end of the home page: the most starred projects filed
/// under a topic that plainly names a kind of app (see `categories::map::word`), as
/// "kind/topic". Each project is shown only once a release of it is found to have a
/// file for this device (the catalog checks, a few at a time).
const SHELVES: [(&str, &str); 13] = [
    ("video/video-player", "Popular on GitHub: Video players"),
    ("music/music-player", "Popular on GitHub: Music players"),
    ("privacy/password-manager", "Popular on GitHub: Password managers"),
    ("develop/terminal-emulator", "Popular on GitHub: Terminals"),
    ("graphics/image-editor", "Popular on GitHub: Image editors"),
    ("games/game", "Popular on GitHub: Games"),
    ("develop/code-editor", "Popular on GitHub: Code editors"),
    ("chat/messenger", "Popular on GitHub: Messengers"),
    ("planning/note-taking", "Popular on GitHub: Note-taking apps"),
    ("files/file-manager", "Popular on GitHub: File managers"),
    ("browsers/browser", "Popular on GitHub: Web browsers"),
    ("news/rss-reader", "Popular on GitHub: Feed readers"),
    ("develop/game-engine", "Popular on GitHub: Game engines"),
];

/// How many projects a page of one of GitHub's lists holds.
const PER_SHELF: usize = 8;

impl ApiRelease {
    /// Is it a test build: by GitHub's own mark, or by a tag that says so or has no
    /// number at all? (A tag that is a word, "continuous", "nightly", "latest", is a
    /// build of whatever is newest, not a release.)
    fn is_test(&self) -> bool {
        self.prerelease
            || crate::version::is_prerelease(&self.tag_name)
            || !self.tag_name.chars().any(|c| c.is_ascii_digit())
    }

    /// Its version: the tag, or its title where the tag names a commit and the title
    /// a version ("build-ffbb3493f8…" is titled "0.0.44-20776").
    fn version(&self) -> String {
        let commit = |part: &str| part.len() == 40 && part.bytes().all(|c| c.is_ascii_hexdigit());
        let title = self.name.as_deref().unwrap_or("").trim();
        let numbered = title.starts_with(|c: char| c.is_ascii_digit()) && !title.contains(char::is_whitespace);
        match numbered && self.tag_name.split('-').any(commit) {
            true => title.to_string(),
            false => self.tag_name.clone(),
        }
    }
}

impl GitHub {
    /// The newest releases of a project, however many programs they are of.
    fn answered(&self, project: &str, count: usize) -> Result<Vec<ApiRelease>> {
        let url = format!("{}/repos/{project}/releases?per_page={count}", self.api);
        let mut releases: Vec<ApiRelease> = serde_json::from_str(&self.http.get(&url)?)?;
        // The one GitHub calls the latest is asked for by itself where the list may not
        // hold it: where all of it is test builds (Brave has thirty between two
        // releases), or it is not in the order of its days (RPCS3's is in that of its
        // tags, which are random).
        let stable: Vec<&str> =
            releases.iter().filter(|r| !r.draft && !r.is_test()).filter_map(|r| r.published_at.as_deref()).collect();
        let day = |published: &str| published.get(..10).unwrap_or(published).to_string();
        let in_order = stable.windows(2).filter(|pair| day(pair[0]) < day(pair[1])).count() < 3;
        if !releases.is_empty() && (stable.is_empty() || !in_order) {
            let latest = self.http.get(&format!("{}/repos/{project}/releases/latest", self.api));
            let latest = latest.ok().and_then(|text| serde_json::from_str::<ApiRelease>(&text).ok());
            if let Some(latest) = latest.filter(|latest| releases.iter().all(|r| r.tag_name != latest.tag_name)) {
                releases.insert(0, latest);
            }
        }
        releases.retain(|release| !release.draft);
        Ok(releases)
    }

    fn newest(&self, project: &str, count: usize) -> Result<Vec<Release>> {
        Ok(self
            .answered(project, count)?
            .into_iter()
            .map(|r| Release {
                prerelease: r.is_test(),
                version: r.version(),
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
}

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
        let repo = self.http.get(&format!("{}/repos/{}", self.api, parts(key).0)).ok();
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
        apps.retain(|app| !app.id.key.eq_ignore_ascii_case(parts(key).0));
        apps.truncate(limit);
        apps
    }

    fn summary(&self, key: &str) -> Result<AppSummary> {
        if !valid_key(key) {
            return Err(Error::NotFound(format!("\"{key}\" is not an owner/repository name")));
        }
        let (project, program) = parts(key);
        let repo: Repo = serde_json::from_str(&self.http.get(&format!("{}/repos/{project}", self.api))?)?;
        let mut app: AppSummary = repo.into();
        if let Some(program) = program {
            // (By the project's name now: it may have been renamed since.)
            let files = crate::several::files(&self.releases(key).unwrap_or_default());
            app.name = crate::several::named(&app.id.key, program, |name| files.contains(name));
            app.id.key = format!("{}#{program}", app.id.key);
        }
        Ok(app)
    }

    fn releases(&self, key: &str) -> Result<Vec<Release>> {
        if !valid_key(key) {
            return Err(Error::NotFound(format!("\"{key}\" is not an owner/repository name")));
        }
        let (project, program) = parts(key);
        let Some(program) = program else {
            let few = self.newest(project, RELEASES_PER_APP)?;
            // (Where more is refused, a project's page has the few it has.)
            return Ok(match crate::several::may_be(project, &few) {
                true => self.newest(project, RELEASES_OF_SEVERAL).unwrap_or(few),
                false => few,
            });
        };
        match crate::several::of_word(project, program, self.newest(project, RELEASES_OF_SEVERAL)?) {
            Some(mine) => Ok(mine),
            None => crate::several::of_word(project, program, self.newest(project, RELEASES_AT_MOST)?)
                .ok_or_else(|| Error::NotFound(format!("{project} has no app called “{program}”."))),
        }
    }

    fn release_titles(&self, key: &str, among: usize) -> Result<Vec<(String, String)>> {
        if !valid_key(key) {
            return Ok(Vec::new());
        }
        let count = if among > RELEASES_PER_APP { RELEASES_OF_SEVERAL } else { RELEASES_PER_APP };
        let releases = self.answered(parts(key).0, count)?;
        Ok(releases.into_iter().map(|r| (r.version(), r.name.unwrap_or_default())).collect())
    }

    fn file_address(&self, key: &str, path: &str) -> Option<String> {
        valid_key(key).then(|| format!("{RAW_HOST}{}/HEAD/{}", parts(key).0, super::path_encode(path)))
    }

    fn about(&self, key: &str) -> Result<Option<String>> {
        if !valid_key(key) {
            return Ok(None);
        }
        let readme: Readme = match self.http.get(&format!("{}/repos/{}/readme", self.api, parts(key).0)) {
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

    /// Nothing there marks an app as being for adults: its own words are gone by.
    #[test]
    fn an_app_is_marked_by_its_own_words() {
        let marked = |said: &str, topic: &str| {
            let answer = serde_json::json!({"name": "harbor", "full_name": "ann/harbor", "owner": {"login": "ann"}, "description": said, "html_url": "https://github.com/ann/harbor", "topics": [topic]});
            AppSummary::from(serde_json::from_value::<Repo>(answer).unwrap()).restricted
        };
        assert!(marked("NSFW gallery", "gallery") && marked("A gallery", "nsfw"));
        assert!(!marked("A gallery", "gallery"));
    }

    /// A project with this list of releases, and this one as the latest.
    struct Project(&'static str, &'static str);
    impl Http for Project {
        fn get(&self, url: &str) -> Result<String> {
            match url.ends_with("/releases/latest") {
                true if self.1.is_empty() => panic!("not asked for where the list will do"),
                true => Ok(self.1.to_string()),
                false => Ok(self.0.to_string()),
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

    #[test]
    fn the_latest_release_is_asked_for_where_the_list_does_not_hold_it() {
        let versions = |list, latest| -> Vec<(String, bool)> {
            let found = GitHub::new(std::sync::Arc::new(Project(list, latest))).releases("a/b").unwrap();
            found.into_iter().map(|r| (r.version, r.prerelease)).collect()
        };
        // All test builds: the release is put before them.
        let nightly = r#"[{"tag_name": "v1.104.21", "prerelease": true, "published_at": "2026-12-24T00:00:00Z"}]"#;
        let stable = r#"{"tag_name": "v1.101.9", "published_at": "2026-12-20T00:00:00Z"}"#;
        assert_eq!(versions(nightly, stable), [("v1.101.9".to_string(), false), ("v1.104.21".to_string(), true)]);
        // In the order of its days, the list is enough.
        let list = r#"[{"tag_name": "v2", "published_at": "2026-12-02T00:00:00Z"},
                       {"tag_name": "v1", "published_at": "2026-12-01T00:00:00Z"}]"#;
        assert_eq!(versions(list, "").len(), 2);
        // A tag that names a commit, with the version for a title.
        let commit = r#"[{"tag_name": "build-ffbb3493f8d33e1fbabec40182d5292a3cdc69ef", "name": "0.0.44-20776",
                          "published_at": "2026-12-19T00:00:00Z"}]"#;
        assert_eq!(versions(commit, "")[0].0, "0.0.44-20776");
    }

    #[test]
    fn keys_are_validated_before_they_reach_a_url() {
        assert!(valid_key("sharkdp/bat"));
        assert!(valid_key("obsidianmd/obsidian-releases"));
        assert!(!valid_key("bat"));
        assert!(!valid_key("a/b/c"));
        assert!(!valid_key("a/b?per_page=100"));
        assert!(!valid_key("../x"));
    }

    /// A project of two apps, one of which is rarely released.
    struct Two;
    impl Http for Two {
        fn get(&self, url: &str) -> Result<String> {
            let release = |tag: &str, file: &str| {
                format!(
                    r#"{{"tag_name":"{tag}","published_at":"2026-12-01T00:00:00Z",
                        "assets":[{{"name":"{file}","browser_download_url":"https://github.com/ann/lamps/{file}"}}]}}"#
                )
            };
            let count = url.split_once("per_page=").and_then(|(_, count)| count.parse::<usize>().ok());
            let Some(count) = count else {
                assert!(url.ends_with("/repos/ann/lamps") || url.ends_with("/repos/ann/lamps/readme"), "{url}");
                return match url.ends_with("/readme") {
                    true => Err(Error::NotFound(url.to_string())),
                    false => Ok(r#"{"id":7,"name":"lamps","full_name":"Ann/lamps","owner":{"login":"Ann"},
                        "html_url":"https://github.com/Ann/lamps","stargazers_count":3}"#
                        .to_string()),
                };
            };
            let mut all: Vec<String> =
                (0..40).map(|n| release(&format!("desk-v2.{}", 90 - n), "lamps-desk-x86_64.AppImage")).collect();
            all.insert(20, release("wall-v1.1", "lamps-wall-x86_64.AppImage"));
            all.push(release("floor-v0.3", "lamps-floor-x86_64.AppImage"));
            all.truncate(count);
            Ok(format!("[{}]", all.join(",")))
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

    #[test]
    fn one_of_a_projects_apps_is_asked_for_by_its_own_id() {
        let github = GitHub::new(std::sync::Arc::new(Two));
        let versions = |key: &str| -> Vec<String> {
            github.releases(key).unwrap().into_iter().map(|release| release.version).collect()
        };
        assert_eq!(versions("ann/lamps").len(), 30, "enough to see the others");
        assert_eq!(versions("ann/lamps#wall"), ["wall-v1.1"]);
        assert_eq!(versions("ann/lamps#floor"), ["floor-v0.3"], "looked for further back");
        assert!(matches!(github.releases("ann/lamps#stairs"), Err(Error::NotFound(_))));
        let app = github.summary("ann/lamps#wall").unwrap();
        assert_eq!((app.id.to_string().as_str(), app.name.as_str()), ("github:Ann/lamps#wall", "Lamps Wall"));
        assert_eq!(app.homepage, "https://github.com/Ann/lamps");
        assert_eq!(github.about("ann/lamps#wall").unwrap(), None);
        // Installed under the project's own id, it is offered its own next, or nothing:
        // never the one that is released more often.
        let device = crate::Platform::preset("linux-x64-debian").unwrap();
        let sources: Vec<std::sync::Arc<dyn Source>> = vec![std::sync::Arc::new(github)];
        let catalog = crate::Catalog::with_sources(device, std::sync::Arc::new(Two), sources, Default::default());
        let whole = AppId::new(SourceKind::GitHub, "ann/lamps");
        let next = |version: &str| match catalog.check_update(&whole, version) {
            crate::catalog::UpdateStatus::Available { version, .. } => version,
            other => format!("{other:?}"),
        };
        assert_eq!((next("floor-v0.1").as_str(), next("wall-v1.0").as_str()), ("floor-v0.3", "wall-v1.1"));
        assert!(next("stairs-v1.0").starts_with("Unknown"), "{}", next("stairs-v1.0"));
        assert!(!valid_key("ann/lamps#") && !valid_key("ann/lamps#a/b") && !valid_key("ann/lamps#wall#floor"));
    }
}
