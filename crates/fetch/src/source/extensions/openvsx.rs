//! Open VSX (open-vsx.org), as its own page of the API describes it (`/swagger-ui`).
//!
//! Endpoints used, none with a sign-in \[seen on 2026-12-29\]:
//! * `GET /api/-/search?query=...&size=...&sortBy=...`
//! * `GET /api/<namespace>/<name>` and `/api/<namespace>/<name>/<version>`: one version, with
//!   a file for each system it is built for (`linux-x64`), or one for all (`universal`).
//! * The files it names, of which `....sha256` beside each `....vsix` holds its checksum.
//!   (The file itself then comes from openvsx.eclipsecontent.org.)

use super::super::addons::day;
use super::{some, Entry, Fetched, Listed, Sum};
use crate::addons::apps::{Key, Site};
use crate::error::{Error, Result};
use crate::http::{url_encode, Http};
use crate::platform::{Arch, Libc, Os, Platform};
use serde::Deserialize;
use std::collections::HashMap;

const SITE: &str = "https://open-vsx.org"; // (not shown)

#[derive(Deserialize)]
struct Found {
    #[serde(deserialize_with = "crate::source::each")]
    extensions: Vec<One>,
    /// How many there are, not only in this answer.
    #[serde(default, rename = "totalSize")]
    total: usize,
}

/// An extension, in a list or by itself.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct One {
    namespace: String,
    name: String,
    version: String,
    display_name: Option<String>,
    description: Option<String>,
    #[serde(default)]
    deprecated: bool,
    #[serde(default)]
    verified: bool,
    #[serde(default)]
    pre_release: bool,
    download_count: Option<u64>,
    timestamp: Option<String>,
    license: Option<String>,
    repository: Option<String>,
    bugs: Option<String>,
    #[serde(default)]
    files: HashMap<String, String>,
    #[serde(default)]
    downloads: HashMap<String, String>,
    #[serde(default)]
    download_sizes: HashMap<String, u64>,
}

/// What Open VSX calls this device.
fn target(platform: &Platform) -> Option<String> {
    let os = match platform.os {
        Os::Windows => "win32", // (not shown)
        Os::MacOs => "darwin",  // (not shown)
        Os::Linux if platform.linux.as_ref().is_some_and(|linux| linux.libc == Libc::Musl) => "alpine", // (not shown)
        Os::Linux => "linux",   // (not shown)
        _ => return None,
    };
    let arch = match platform.arch {
        Arch::X86_64 => "x64",                             // (not shown)
        Arch::Aarch64 => "arm64",                          // (not shown)
        Arch::Arm32 => "armhf",                            // (not shown)
        Arch::X86 if platform.os == Os::Windows => "ia32", // (not shown)
        _ => return None,
    };
    Some(format!("{os}-{arch}"))
}

/// Text of the extension's own that is none: a name for one in another file of its
/// (`%gitlens.license%`).
fn own_words(text: Option<String>) -> Option<String> {
    some(text).filter(|text| !text.starts_with('%'))
}

impl One {
    /// `None` for one that no id can be made of.
    fn entry(self, platform: Option<&Platform>) -> Option<Entry> {
        let key = Key { site: Site::OpenVsx, whose: &self.namespace, name: &self.name }.id();
        let read = Key::read(&key.key)?;
        let name = own_words(self.display_name).unwrap_or_else(|| self.name.clone());
        let mut entry = Entry::new(&read, &name);
        entry.word = format!("{}.{}", self.namespace, self.name);
        entry.prerelease = self.pre_release;
        entry.published = day(self.timestamp.as_deref());
        let app = &mut entry.app;
        app.author = self.namespace;
        app.summary = own_words(self.description).unwrap_or_default();
        app.license = own_words(self.license);
        app.downloads = self.download_count;
        app.verified = self.verified;
        app.icon_url = self.files.get("icon").filter(|url| ours(url)).cloned(); // (not shown)
        let code = self.repository.map(|url| url.trim_end_matches(".git").trim_start_matches("git+").to_string());
        app.links = [("source", code), ("bugs", self.bugs)] // (not shown)
            .into_iter()
            .filter_map(|(what, url)| Some((what, url.filter(|url| super::https(url))?)))
            .collect();
        app.warning =
            self.deprecated.then(|| "Its maker has marked it as deprecated: it is no longer looked after.".into());
        match platform {
            // (A list has the file for one system, whichever that is.)
            None => entry.version = Some(self.version),
            Some(platform) => {
                let universal = "universal".to_string(); // (not shown)
                let has = |target: &String| self.downloads.contains_key(target);
                if let Some(target) = target(platform).into_iter().chain([universal]).find(has) {
                    let url = self.downloads[&target].clone();
                    if let Some(start) = url.strip_suffix(".vsix").filter(|_| ours(&url)) {
                        entry.file = Some(Fetched {
                            name: url.rsplit('/').next().unwrap_or_default().to_string(),
                            sum: Sum::At(format!("{start}.sha256")),
                            url,
                        });
                        entry.size = self.download_sizes.get(&target).copied().filter(|size| *size > 0);
                        entry.version = Some(self.version);
                    }
                }
            }
        }
        Some(entry)
    }
}

fn ours(url: &str) -> bool {
    url.strip_prefix(SITE).is_some_and(|rest| rest.starts_with('/')) && super::https(url)
}

fn read(answer: &str) -> Result<(Vec<Entry>, usize)> {
    let found: Found = serde_json::from_str(answer)?;
    let kept = found.extensions.into_iter().filter(|one| !one.deprecated);
    Ok((kept.filter_map(|one| one.entry(None)).collect(), found.total))
}

pub(super) fn most_used(http: &dyn Http, limit: usize) -> Result<Listed> {
    let url = format!("{SITE}/api/-/search?size={limit}&sortBy=downloadCount&sortOrder=desc");
    let (all, total) = read(&http.get(&url)?)?;
    Ok(Listed { all, whole: true, more: total > limit })
}

pub(super) fn search(http: &dyn Http, typed: &str) -> Result<Vec<Entry>> {
    read(&http.get(&format!("{SITE}/api/-/search?query={}&size=20&sortBy=relevance", url_encode(typed)))?)
        .map(|(all, _)| all)
}

fn read_one(http: &dyn Http, key: &Key, version: Option<&str>) -> Result<One> {
    let version = match version {
        None => String::new(),
        Some(version) if crate::model::valid_key(crate::model::SourceKind::Homebrew, version) => format!("/{version}"),
        Some(_) => return Err(Error::NotFound("That version of this add-on is no longer offered.".to_string())),
    };
    Ok(serde_json::from_str(&http.get(&format!("{SITE}/api/{}/{}{version}", key.whose, key.name))?)?)
}

pub(super) fn one(http: &dyn Http, key: &Key, version: Option<&str>, platform: &Platform) -> Result<Entry> {
    let entry = read_one(http, key, version)?.entry(Some(platform));
    // (Its page is found however the name is capitalised. The id is as Open VSX has it.)
    entry.ok_or_else(|| super::nothing_there(&key.id().key))
}

pub(super) fn about(http: &dyn Http, key: &Key) -> Result<Option<String>> {
    match read_one(http, key, None)?.files.get("readme").filter(|url| ours(url)) {
        Some(url) => Ok(some(Some(http.get(url)?))),
        None => Ok(None),
    }
}
