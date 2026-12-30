//! Homebrew on Linux: programs for the command line, ready built, in a folder of
//! Homebrew's own beside the system's packages. <https://docs.brew.sh/Homebrew-on-Linux>
//!
//! Homebrew's casks are Mac apps (see [`super::homebrew`]); its formulae are the rest, and
//! most are built for Linux too. They are newer than a distribution's own packages, change
//! nothing of the system, and are the way to such programs on one that is a single
//! read-only image. A formula goes by `formula/<name>` here, since a cask can have the
//! same name and be something else.
//!
//! Homebrew does the installing (see the installing crate's `brew`), so what it installed
//! is known by its folders.

use super::Source;
use crate::asset::{AssetInfo, Format, TargetArch, TargetOs};
use crate::error::{Error, Result};
use crate::http::Http;
use crate::model::{AppId, AppSummary, Asset, Release, SourceKind};
use crate::platform::{Arch, Libc, Os, Platform};
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The one place Homebrew's ready-built programs work from.
pub const PREFIX: &str = "/home/linuxbrew/.linuxbrew"; // (not shown)
/// What a key begins with that is a formula's.
pub const FORMULA: &str = "formula/"; // (not shown)
/// How many formulae's details one search fetches.
const DETAILS_PER_SEARCH: usize = 5;

pub struct LinuxBrew {
    http: Arc<dyn Http>,
    api: String,
    arch: Arch,
    prefix: PathBuf,
}

#[derive(Deserialize)]
struct Analytics {
    #[serde(default, deserialize_with = "super::each")]
    items: Vec<Installs>,
}

#[derive(Deserialize)]
struct Installs {
    formula: String,
    /// With thousands separators: "80,981".
    #[serde(default)]
    count: String,
}

#[derive(Deserialize)]
struct Formula {
    name: String,
    desc: Option<String>,
    license: Option<String>,
    homepage: Option<String>,
    versions: Versions,
    #[serde(default)]
    revision: u32,
    #[serde(default)]
    bottle: serde_json::Value,
    #[serde(default)]
    deprecated: bool,
    #[serde(default)]
    disabled: bool,
}

#[derive(Deserialize)]
struct Versions {
    stable: Option<String>,
}

impl Formula {
    /// Is it ready built for this processor? One that is not would be built here, which
    /// needs a compiler and can take hours: it is not offered.
    fn built_for(&self, arch: Arch) -> bool {
        let wanted = match arch {
            Arch::X86_64 => "x86_64_linux", // (not shown)
            Arch::Aarch64 => "arm64_linux", // (not shown)
            _ => return false,
        };
        let files = self.bottle.get("stable").and_then(|stable| stable.get("files")); // (not shown)
        files.is_some_and(|files| files.get(wanted).is_some() || files.get("all").is_some())
    }

    /// Its version as its folder is named: with the times it was built again after it.
    fn version(&self) -> Option<String> {
        let stable = self.versions.stable.clone()?;
        Some(if self.revision > 0 { format!("{stable}_{}", self.revision) } else { stable })
    }

    fn summary(&self) -> AppSummary {
        let id = AppId::new(SourceKind::Homebrew, format!("{FORMULA}{}", self.name));
        let page = crate::model::source_page(&id, "").unwrap_or_default();
        let mut app = AppSummary::new(id, self.name.clone());
        app.summary = self.desc.clone().unwrap_or_default();
        app.license = self.license.clone();
        app.homepage = self.homepage.clone().filter(|url| url.starts_with("https://")).unwrap_or(page);
        app.version = self.version();
        if self.deprecated || self.disabled {
            app.warning = Some("Homebrew marks this app as no longer maintained.".to_string());
        }
        app
    }
}

/// The name a key is of.
fn name_of(key: &str) -> Option<&str> {
    key.strip_prefix(FORMULA).filter(|_| crate::model::valid_key(SourceKind::Homebrew, key))
}

/// The newest version of `name` in a Homebrew's cellar, where it is installed.
pub fn installed_at(prefix: &Path, name: &str) -> Option<String> {
    let versions = std::fs::read_dir(prefix.join("Cellar").join(name)).ok()?; // (not shown)
    versions
        .flatten()
        .filter(|folder| folder.path().join("INSTALL_RECEIPT.json").is_file()) // (not shown)
        .filter_map(|folder| folder.file_name().into_string().ok())
        .max_by(|a, b| crate::version::compare_deb(a, b))
}

/// Is the Homebrew at `prefix` this person's own? There is one place for it on a computer,
/// and its programs are whatever the account that has it puts there: another account's is
/// not run, and what it installed is not said to be this person's. (The folder it is in may
/// be the system's.)
pub fn is_the_persons(prefix: &Path) -> bool {
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::MetadataExt;
        let Ok(me) = std::fs::metadata("/proc/self") else { return false };
        let is_safe = |place: &Path, systems: bool| {
            let Ok(there) = std::fs::metadata(place) else { return !place.exists() };
            let owner = there.uid() == me.uid() || (systems && there.uid() == 0);
            // (Its own installer lets the person's group write there, which on most systems is
            // the person alone. In a folder with the sticky bit, as `/tmp`, everybody may
            // write, and nobody may touch what is another's.)
            let group = there.gid() == me.gid() || (systems && there.gid() == 0);
            let others = there.mode() & 0o002 != 0 || (there.mode() & 0o020 != 0 && !group);
            let others = others && there.mode() & 0o1000 == 0;
            owner && !others
        };
        let bin = prefix.join("bin"); // (not shown)
        let brew = bin.join("brew"); // (not shown)
        prefix.parent().is_none_or(|room| is_safe(room, true))
            && [prefix, &bin, &brew].iter().all(|place| is_safe(place, false))
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = prefix;
        true
    }
}

impl LinuxBrew {
    pub fn new(http: Arc<dyn Http>, platform: &Platform) -> LinuxBrew {
        LinuxBrew {
            http,
            api: super::homebrew::BREW_API.to_string(),
            arch: platform.arch,
            prefix: PathBuf::from(PREFIX),
        }
    }

    /// Look for what is installed somewhere else (a test's folder).
    pub fn installed_under(mut self, prefix: &Path) -> LinuxBrew {
        self.prefix = prefix.to_path_buf();
        self
    }

    fn formula(&self, key: &str) -> Result<Formula> {
        let name = name_of(key).ok_or_else(|| Error::NotFound(format!("\"{key}\" is not a formula")))?; // (not shown)
        Ok(serde_json::from_str(&self.http.get(&format!("{}/formula/{name}.json", self.api))?)?)
        // (not shown)
    }

    fn found(&self, formula: &Formula) -> AppSummary {
        let mut app = formula.summary();
        app.installed_version = self.has(&formula.name);
        app
    }

    /// The version of `name` the person has.
    fn has(&self, name: &str) -> Option<String> {
        installed_at(&self.prefix, name).filter(|_| is_the_persons(&self.prefix))
    }

    /// The names of the formulae, the most asked for first. (Of installs somebody asked
    /// for: what comes along with others is not something to look for.)
    fn names(&self) -> Result<Vec<(String, u64)>> {
        let url = format!("{}/analytics/install-on-request/homebrew-core/30d.json", self.api); // (not shown)
        let list: serde_json::Value = serde_json::from_str(&self.http.get(&url)?)?;
        let count = |text: &str| text.chars().filter(char::is_ascii_digit).collect::<String>().parse().unwrap_or(0);
        // This one is by formula, with how it was asked for under each ("wget", "wget
        // --HEAD"); the other lists of the kind are one after another. Both are read.
        if let Some(by_name) = list.get("formulae").and_then(|formulae| formulae.as_object()) {
            let counted = |ways: &serde_json::Value| -> u64 {
                let ways = ways.as_array().into_iter().flatten();
                ways.filter_map(|way| way.get("count")?.as_str()).map(count).sum()
            };
            let mut names: Vec<(String, u64)> =
                by_name.iter().map(|(name, ways)| (name.clone(), counted(ways))).collect();
            names.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
            return Ok(names);
        }
        let list: Analytics = serde_json::from_value(list)?;
        Ok(list.items.into_iter().map(|item| (item.formula, count(&item.count))).collect())
    }
}

impl Source for LinuxBrew {
    fn kind(&self) -> SourceKind {
        SourceKind::Homebrew
    }

    /// Its programs are built for glibc and these two processors. Not on Ubuntu Touch or
    /// Crumpet OS, which have no place for them.
    fn available_on(&self, platform: &Platform) -> bool {
        use crate::platform::LinuxFamily;
        platform.os == Os::Linux
            && matches!(platform.arch, Arch::X86_64 | Arch::Aarch64)
            && platform.linux.as_ref().is_some_and(|linux| {
                linux.libc == Libc::Gnu && !linux.ubuntu_touch && linux.family != LinuxFamily::CrumpetOs
            })
    }

    /// What the person asked Homebrew for, by its key.
    fn installed_names(&self) -> Vec<String> {
        let folders = std::fs::read_dir(self.prefix.join("Cellar")).into_iter().flatten().flatten(); // (not shown)
        let mut names: Vec<String> = folders
            .filter_map(|folder| {
                let name = folder.file_name().into_string().ok()?;
                let version = self.has(&name)?;
                let receipt = std::fs::read_to_string(folder.path().join(version).join("INSTALL_RECEIPT.json")).ok()?; // (not shown)
                let receipt: serde_json::Value = serde_json::from_str(&receipt).ok()?;
                let asked = receipt.get("installed_on_request").and_then(|asked| asked.as_bool()) == Some(true); // (not shown)
                asked.then(|| format!("{FORMULA}{name}"))
            })
            .collect();
        names.sort();
        names
    }

    fn on_device(&self, key: &str) -> Option<(String, Option<PathBuf>)> {
        Some((self.has(name_of(key)?)?, None))
    }

    fn search(&self, query: &str, limit: usize) -> Result<Vec<AppSummary>> {
        self.search_in_full(query, limit).map(|(hits, _)| hits)
    }

    fn search_in_full(&self, query: &str, limit: usize) -> Result<(Vec<AppSummary>, bool)> {
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        if words.iter().map(String::len).sum::<usize>() < 2 {
            return Ok((Vec::new(), true));
        }
        let joined = words.join("-");
        let mut matches: Vec<(String, u64)> = self
            .names()?
            .into_iter()
            .filter(|(name, _)| words.iter().all(|word| name.contains(word.as_str())))
            .filter(|(name, _)| crate::model::valid_key(SourceKind::Homebrew, &format!("{FORMULA}{name}")))
            .collect();
        // The one of that very name first, whatever is asked for more.
        matches.sort_by_key(|(name, _)| *name != joined);
        matches.truncate(limit.min(DETAILS_PER_SEARCH));
        let mut all = true;
        let hits = matches
            .into_iter()
            .filter_map(|(name, count)| {
                // One whose details cannot be fetched is left out, not an error.
                let Ok(formula) = self.formula(&format!("{FORMULA}{name}")) else {
                    all = false;
                    return None;
                };
                let mut app = formula.built_for(self.arch).then(|| self.found(&formula))?;
                app.popularity = Some(count);
                Some(app)
            })
            .collect();
        Ok((hits, all))
    }

    fn search_hits_are_final(&self) -> Option<&'static str> {
        Some(Format::BrewFormula.label())
    }

    fn summary(&self, key: &str) -> Result<AppSummary> {
        self.formula(key).map(|formula| self.found(&formula))
    }

    fn releases(&self, key: &str) -> Result<Vec<Release>> {
        let formula = self.formula(key)?;
        let Some(version) = formula.version().filter(|_| formula.built_for(self.arch) && !formula.disabled) else {
            return Ok(Vec::new());
        };
        Ok(vec![Release {
            version,
            published: String::new(),
            prerelease: false,
            downloads: None,
            notes: String::new(),
            assets: vec![Asset {
                name: formula.name.clone(),
                size: 0,
                url: format!("https://formulae.brew.sh/formula/{}", formula.name), // (not shown)
                digest: None,
                info: Some(AssetInfo {
                    format: Format::BrewFormula,
                    os: TargetOs::Known(Os::Linux),
                    // Homebrew takes the build for this processor.
                    arch: TargetArch::Unknown,
                    libc: None,
                    tv: false,
                    debug: false,
                    android: None,
                }),
                adds_source: None,
                classic: false,
            }],
        }])
    }
}

#[cfg(test)]
mod tests;
