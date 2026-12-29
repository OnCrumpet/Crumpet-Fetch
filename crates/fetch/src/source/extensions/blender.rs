//! Blender's own site for extensions (extensions.blender.org): one list of all of them, as
//! Blender 4.2 and later read it themselves (`GET /api/v1/extensions/`, 1.2 MB, documented
//! in Blender's manual under "Creating a Static Extensions Repository").
//! \[Seen on 2026-12-29: 1815 entries, 1498 of them add-ons and 309 themes. One that is built
//! for each system has an entry for each. None says how much it is used.\]

use super::{Entry, Fetched, Sum};
use crate::addons::apps::{Key, Site};
use crate::error::Result;
use crate::http::Http;
use crate::platform::{Arch, Os, Platform};
use serde::Deserialize;

const LIST: &str = "https://extensions.blender.org/api/v1/extensions/"; // (not shown)
const HOST: &str = "https://extensions.blender.org/"; // (not shown)

#[derive(Deserialize)]
struct List {
    #[serde(deserialize_with = "crate::source::each")]
    data: Vec<One>,
    /// What Blender itself no longer installs. (Empty when it was seen.)
    #[serde(default)]
    blocklist: Vec<Blocked>,
}

#[derive(Deserialize)]
struct Blocked {
    id: String,
}

#[derive(Deserialize)]
struct One {
    id: String,
    name: String,
    version: String,
    #[serde(default)]
    tagline: String,
    archive_hash: String,
    archive_size: u64,
    archive_url: String,
    website: String,
    #[serde(default)]
    maintainer: String,
    #[serde(default)]
    license: Vec<String>,
    /// None: all of them.
    #[serde(default)]
    platforms: Vec<String>,
    blender_version_min: String,
    /// The first in which it no longer works.
    blender_version_max: Option<String>,
}

/// What Blender calls this device.
fn name_of(platform: &Platform) -> Option<&'static str> {
    Some(match (platform.os, platform.arch) {
        (Os::Linux, Arch::X86_64) => "linux-x64",        // (not shown)
        (Os::Linux, Arch::Aarch64) => "linux-arm64",     // (not shown)
        (Os::Windows, Arch::X86_64) => "windows-x64",    // (not shown)
        (Os::Windows, Arch::Aarch64) => "windows-arm64", // (not shown)
        (Os::MacOs, Arch::X86_64) => "macos-x64",        // (not shown)
        (Os::MacOs, Arch::Aarch64) => "macos-arm64",     // (not shown)
        _ => return None,
    })
}

impl One {
    fn entry(self, device: Option<&str>) -> Option<Entry> {
        let key = self.website.strip_prefix(HOST)?.trim_end_matches('/');
        let key = format!("{}/{key}", Site::Blender.word());
        // (Asset libraries are filed under a kind of their own, and are no add-ons.)
        let mut entry = Entry::new(&Key::read(&key)?, &self.name);
        let plain = |c: char| c.is_ascii_alphanumeric() || c == '_';
        if self.id.is_empty() || !self.id.chars().all(plain) {
            return None;
        }
        entry.word = self.id;
        entry.app.author = self.maintainer;
        entry.app.summary = self.tagline;
        let licences: Vec<&str> = self.license.iter().map(|one| one.trim_start_matches("SPDX:")).collect(); // (not shown)
        entry.app.license = Some(licences.join(", ")).filter(|all| !all.is_empty());
        entry.app_from = Some(self.blender_version_min);
        entry.app_before = self.blender_version_max;
        let fits = self.platforms.is_empty() || device.is_some_and(|device| self.platforms.iter().any(|p| p == device));
        if let (true, true, Some(sum)) =
            (fits, self.archive_url.starts_with(HOST), self.archive_hash.strip_prefix("sha256:"))
        {
            entry.file = Some(Fetched {
                name: self.archive_url.rsplit('/').next().unwrap_or_default().to_string(),
                sum: Sum::Said(sum.to_string()),
                url: self.archive_url,
            });
            entry.size = Some(self.archive_size).filter(|size| *size > 0);
            entry.version = Some(self.version);
        }
        Some(entry)
    }
}

/// All that have a file for this device, in the site's own order.
pub(super) fn list(http: &dyn Http, platform: &Platform) -> Result<Vec<Entry>> {
    let list: List = serde_json::from_str(&http.get(LIST)?)?;
    let device = name_of(platform);
    let mut seen = std::collections::HashSet::new();
    let blocked = |one: &One| list.blocklist.iter().any(|gone| gone.id == one.id);
    let data = list.data.into_iter().filter(|one| !blocked(one));
    let all = data.filter_map(|one| one.entry(device)).filter(|entry| entry.version.is_some());
    Ok(all.filter(|entry| seen.insert(entry.app.id.clone())).collect())
}
