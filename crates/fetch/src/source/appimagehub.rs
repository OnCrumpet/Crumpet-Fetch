//! AppImageHub: the list of Linux apps that are one file each, kept by the people who
//! make the format. <https://appimage.github.io>
//!
//! It says what an app is, whose, and where its files are, nearly always a project's
//! releases on a code host. An app gets on it by starting: each is run by a machine
//! when it is handed in, and again when its entry changes. The files themselves are
//! read from the project, by the source that reads that host. [The list, 3.7 MB, is
//! under the MIT licence, as its repository says.]

use super::hosts::{newest, only, project_at, Hosts};
use super::kept_list::{best, KeptList, Part};
use super::Source;
use crate::error::{Error, Result};
use crate::http::Http;
use crate::model::{AppId, AppSummary, Asset, Release, SourceKind};
use crate::platform::{Os, Platform};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const FEED: &str = "https://appimage.github.io/feed.json"; // (not shown)
/// Where the pictures its entries name are.
const PICTURES: &str = "https://appimage.github.io/database/"; // (not shown)

/// What is kept of an entry.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Entry {
    name: String,
    about: String,
    author: String,
    license: String,
    categories: Vec<String>,
    /// Its project on a code host, as its page's address; empty where it has none.
    project: String,
    /// The file itself, for the few whose makers serve it on their own site.
    file: String,
    icon: String,
    pictures: Vec<String>,
}

#[derive(Deserialize)]
struct Feed {
    #[serde(deserialize_with = "super::each")]
    items: Vec<Item>,
}

#[derive(Deserialize)]
struct Item {
    name: String,
    #[serde(default, deserialize_with = "super::or_nothing")]
    description: String,
    /// One text of freedesktop's categories, with semicolons between them, in a list.
    #[serde(default, deserialize_with = "super::or_nothing")]
    categories: Vec<Option<String>>,
    #[serde(default, deserialize_with = "super::or_nothing")]
    authors: Vec<Author>,
    license: Option<String>,
    #[serde(default, deserialize_with = "super::or_nothing")]
    links: Vec<Link>,
    #[serde(default, deserialize_with = "super::or_nothing")]
    icons: Vec<Option<String>>,
    #[serde(default, deserialize_with = "super::or_nothing")]
    screenshots: Vec<Option<String>>,
}

#[derive(Deserialize)]
struct Author {
    name: Option<String>,
}

#[derive(Deserialize)]
struct Link {
    #[serde(rename = "type")]
    kind: Option<String>,
    url: Option<String>,
}

impl Item {
    fn kept(self) -> Option<Entry> {
        if !crate::model::valid_key(SourceKind::AppImageHub, &self.name) {
            return None;
        }
        let of = |wanted: &str| {
            let mut links = self.links.iter().filter(|link| link.kind.as_deref() == Some(wanted));
            links.find_map(|link| link.url.as_deref())
        };
        // "GitHub" gives the project's name alone, "Download" an address in full.
        let named = of("GitHub").and_then(|name| project_at(&format!("https://github.com/{}", name.trim_matches('/')))); // (not shown)
        let download = of("Download"); // (not shown)
        let project = named.or_else(|| download.and_then(project_at));
        let file = download.filter(|url| {
            let path = url.split(['?', '#']).next().unwrap_or("");
            project.is_none() && url.starts_with("https://") && path.to_lowercase().ends_with(".appimage")
        });
        if project.is_none() && file.is_none() {
            return None;
        }
        let picture = |path: &String| {
            let plain = !path.contains("..") && !path.contains(['?', '#', '\\', ':']);
            plain.then(|| format!("{PICTURES}{}", super::path_encode(path)))
        };
        Some(Entry {
            project: project.as_ref().and_then(|id| crate::model::source_page(id, "")).unwrap_or_default(),
            file: file.unwrap_or_default().to_string(),
            // (Some makers wrote theirs for a web page.)
            about: super::kept_list::one_line(&crate::news::without_tags(&self.description)),
            author: self.authors.iter().find_map(|author| author.name.clone()).unwrap_or_default(),
            license: self.license.clone().unwrap_or_default(),
            categories: self
                .categories
                .iter()
                .flatten()
                .flat_map(|all| all.split(';'))
                .map(|name| name.trim().to_string())
                .filter(|name| !name.is_empty())
                .collect(),
            icon: self.icons.iter().flatten().find(|p| p.ends_with(".png")).and_then(picture).unwrap_or_default(),
            pictures: self.screenshots.iter().flatten().filter_map(picture).take(4).collect(),
            name: self.name,
        })
    }
}

fn read(_: &str, fetched: &Path) -> Result<Vec<Entry>> {
    let feed: Feed = serde_json::from_reader(std::io::BufReader::new(std::fs::File::open(fetched)?))?;
    Ok(feed.items.into_iter().filter_map(Item::kept).collect())
}

impl Entry {
    fn project(&self) -> Option<AppId> {
        project_at(&self.project)
    }

    fn summary(&self) -> AppSummary {
        let id = AppId::new(SourceKind::AppImageHub, self.name.clone());
        let homepage =
            if self.project.is_empty() { crate::model::source_page(&id, "") } else { Some(self.project.clone()) };
        let mut app = AppSummary::new(id, self.name.replace('_', " "));
        app.summary = self.about.clone();
        app.author = self.author.clone();
        app.homepage = homepage.unwrap_or_default();
        app.license = Some(self.license.clone()).filter(|license| !license.is_empty());
        app.icon_url = Some(self.icon.clone()).filter(|icon| !icon.is_empty());
        crate::categories::map::file_freedesktop(&mut app, &self.categories);
        app.restricted = crate::parental::speaks_of_adult_things([self.name.as_str(), self.about.as_str()]);
        app
    }
}

/// Is a file of a project its AppImage?
fn is_appimage(name: &str) -> bool {
    name.to_lowercase().ends_with(".appimage")
}

pub struct AppImageHub {
    list: KeptList<Entry>,
    hosts: Hosts,
}

impl AppImageHub {
    pub fn new(http: Arc<dyn Http>, dir: PathBuf, hosts: Hosts) -> AppImageHub {
        let part = Part { name: "appimagehub", url: FEED.to_string() }; // (not shown)
        AppImageHub { list: KeptList::new(http, dir, vec![part], read), hosts }
    }

    fn entry(&self, key: &str) -> Result<Entry> {
        let all = self.list.all()?;
        all.iter()
            .find(|entry| entry.name.eq_ignore_ascii_case(key))
            .cloned()
            .ok_or_else(|| Error::NotFound(format!("AppImageHub has nothing called \"{key}\".")))
    }
}

impl Source for AppImageHub {
    fn kind(&self) -> SourceKind {
        SourceKind::AppImageHub
    }

    fn available_on(&self, platform: &Platform) -> bool {
        platform.os == Os::Linux
    }

    fn search(&self, query: &str, limit: usize) -> Result<Vec<AppSummary>> {
        self.search_in_full(query, limit).map(|(hits, _)| hits)
    }

    /// (Its hits are not final: a good part of the list has stopped offering an AppImage
    /// since it got on it, so the catalog asks each hit's project.)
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

    fn summary(&self, key: &str) -> Result<AppSummary> {
        self.entry(key).map(|entry| entry.summary())
    }

    fn tags(&self, key: &str) -> Vec<String> {
        self.entry(key).map(|entry| entry.categories).unwrap_or_default()
    }

    fn pictures(&self, key: &str) -> Vec<String> {
        self.entry(key).map(|entry| entry.pictures).unwrap_or_default()
    }

    fn about(&self, key: &str) -> Result<Option<String>> {
        match self.entry(key)?.project() {
            Some(project) => self.hosts.about(&project),
            None => Ok(None),
        }
    }

    fn file_address(&self, key: &str, path: &str) -> Option<String> {
        self.hosts.file_address(&self.entry(key).ok()?.project()?, path)
    }

    fn versions(&self, keys: &[String]) -> Vec<(String, String)> {
        keys.iter().filter_map(|key| Some((key.clone(), newest(&self.releases(key).ok()?)?))).collect()
    }

    fn releases(&self, key: &str) -> Result<Vec<Release>> {
        let entry = self.entry(key)?;
        if let Some(project) = entry.project() {
            return Ok(only(self.hosts.releases(&project)?, is_appimage));
        }
        // The maker's own link: always their newest, and no word of which that is.
        let name = entry.file.split(['?', '#']).next().unwrap_or("").rsplit('/').next().unwrap_or("").to_string();
        Ok(vec![Release {
            version: "latest".to_string(),
            published: String::new(),
            prerelease: false,
            downloads: None,
            notes: String::new(),
            assets: vec![Asset {
                name,
                size: 0,
                url: entry.file,
                digest: None,
                info: None,
                adds_source: None,
                classic: false,
            }],
        }])
    }
}

#[cfg(test)]
mod tests;
