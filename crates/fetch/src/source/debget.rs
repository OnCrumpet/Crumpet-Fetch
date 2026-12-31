//! deb-get's list: which makers publish a Debian package themselves, and where.
//! <https://github.com/wimpysworld/deb-get>
//!
//! Each entry is a few lines of shell that deb-get runs. Here they are only read, never
//! run: what the program is called, its website, and which project's releases or which
//! package repository of the maker's its `.deb` is in. An entry that says it in another
//! way (a page of the maker's website taken apart) is left out, and so are Launchpad's
//! personal archives, which are other people's builds. [The list is under the MIT
//! licence.]
//!
//! What is installed is the maker's package, and from then on it is the system's (see
//! `plan::PackageTool`).

mod made_for;

use super::hosts::{newest, only, Hosts};
use super::kept_list::{best, each_file, KeptList, Part};
use super::Source;
use crate::asset::{Format, TargetArch, TargetOs};
use crate::error::{Error, Result};
use crate::http::Http;
use crate::model::{AppId, AppSummary, Asset, Release, SourceKind};
use crate::platform::{Arch, LinuxFamily, Os, Platform};
use made_for::MadeFor;
use serde::{Deserialize, Serialize};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

const LIST: &str = "https://codeload.github.com/wimpysworld/deb-get/tar.gz/HEAD"; // (not shown)

/// Where an entry's package is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Place {
    /// A project's releases, and what the file's name is looked for with, as a pattern
    /// (empty where the entry's could not be read: any `.deb` of the project's).
    Project { project: String, pattern: String },
    /// The maker's own package repository, as a line of apt's sources names it. In each
    /// part `${UPSTREAM_CODENAME}` and the like stand for what this system is.
    Repository { base: String, suite: String, component: String },
}

/// What is kept of an entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Entry {
    /// The package's name, which is the entry's too.
    package: String,
    name: String,
    about: String,
    website: String,
    /// The processors there is a package for, as Debian names them.
    arches: Vec<String>,
    /// The releases of Debian and Ubuntu it is for; empty: any.
    releases: Vec<String>,
    place: Place,
}

/// The value of `NAME="value"` where a line sets it to a plain text, or to one with only
/// the variables that are known here.
fn set<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    text.lines().find_map(|line| {
        let value = line.trim_start().strip_prefix(name)?.strip_prefix("=\"")?;
        value.split_once('"').map(|(value, _)| value)
    })
}

/// Is every variable in a text one that is known (see [`System::filled`])?
fn known(text: &str) -> bool {
    let named = ["${UPSTREAM_CODENAME}", "${UPSTREAM_ID}", "${HOST_ARCH}"]; // (not shown)
    let rest = named.iter().fold(text.to_string(), |rest, name| rest.replace(name, ""));
    // (A part worked out by a command, "`" or "$(", is caught here too.)
    !rest.contains(['$', '`'])
}

/// A pattern of an entry's with this processor's names in it: Debian's, and the system's.
fn for_processor(pattern: &str, arch: Arch) -> String {
    let cpu = match arch {
        Arch::X86_64 => "x86_64",
        Arch::Aarch64 => "aarch64",
        Arch::X86 => "i686",
        Arch::Arm32 => "armv7l",
        Arch::Riscv64 => "riscv64",
    };
    pattern.replace("${HOST_ARCH}", debian_arch(arch)).replace("${HOST_CPU}", cpu)
}

/// The most searches of one entry that are read.
const MOST_SEARCHES: usize = 16;

/// What an entry looks for among a project's files: what follows the name of the field
/// in its searches of GitHub's answer (`grep "browser_download_url.*_amd64\.deb\""`).
/// An entry may search once for each kind of processor. Any of them will do here: which
/// of the files found is for this one is told from their names, as on a project's page.
fn pattern(text: &str) -> String {
    // A variable that does not name the processor is anything at all: which release of the system
    // a file is for is told from its name as well (see [`made_for`]).
    let other = regex::Regex::new(r"\$\{[A-Za-z_]+[^}]*\}").expect("the pattern is a fixed one"); // (not shown)
    let mut searched = Vec::new();
    // (No entry has more than three. Each is read into a small machine of its own, which takes
    // time: an entry with thousands of them would hold up the whole list.)
    let searches = text.lines().filter_map(|line| line.split_once("browser_download_url."));
    for (_, after) in searches.take(MOST_SEARCHES) {
        let end = after.find("\\\"").or_else(|| after.find('"')).unwrap_or(after.len());
        let found = after[..end].trim_start_matches('*');
        let found = other.replace_all(found, |held: &regex::Captures| match &held[0] {
            named @ ("${HOST_ARCH}" | "${HOST_CPU}") => named.to_string(), // (not shown)
            _ => ".*".to_string(),
        });
        let plain = for_processor(&found, Arch::X86_64);
        let read = regex::RegexBuilder::new(&plain).size_limit(1 << 20).build();
        if read.is_ok() && found.contains("deb") && !plain.contains('$') {
            searched.push(format!("(?:{found})")); // (not shown)
        }
    }
    searched.join("|")
}

/// Read one entry, where what it says is said in a way that can be read.
fn entry(package: &str, text: &str) -> Option<Entry> {
    if !crate::model::valid_key(SourceKind::DebGet, package) {
        return None;
    }
    // Which release is asked for is in the second word, "latest" or nothing.
    let named = |function: &str| -> Option<&str> {
        let line = text.lines().find_map(|line| line.trim_start().strip_prefix(function))?;
        line.trim_start().strip_prefix('"')?.split_once('"').map(|(project, _)| project)
    };
    let place = if let Some(project) = named("get_github_releases ") {
        Place::Project { project: format!("https://github.com/{project}"), pattern: pattern(text) }
    } else if let Some(project) = named("get_gitlab_releases ") {
        Place::Project { project: format!("https://gitlab.com/{project}"), pattern: pattern(text) }
    } else {
        // (With two repositories, one is chosen by the system it is: left out.)
        let mut lines = text.lines().filter(|line| line.trim_start().starts_with("APT_REPO_URL=")); // (not shown)
        let line = lines.next().filter(|_| lines.next().is_none())?;
        let value = set(line, "APT_REPO_URL")?; // (not shown)
                                                // Only over https: the list of packages is what says a package is the maker's,
                                                // and its signature is not looked at here.
        let mut words = value.split_whitespace();
        let (base, suite, component) = (words.next()?, words.next()?, words.next()?);
        if !base.starts_with("https://") || !known(value) || text.contains("PPA=") {
            return None;
        }
        Place::Repository {
            base: base.trim_end_matches('/').to_string(),
            suite: suite.trim_matches('/').to_string(),
            component: component.to_string(),
        }
    };
    if let Place::Project { project, .. } = &place {
        super::hosts::project_at(project)?;
    }
    let words = |name: &str| -> Vec<String> {
        set(text, name).unwrap_or_default().split_whitespace().map(str::to_string).collect()
    };
    // (Said twice where it depends on the system's release: then any of them may do, and the
    // project's files show which there are.)
    let mut arches: Vec<String> = Vec::new();
    for word in text.lines().filter_map(|line| set(line, "ARCHS_SUPPORTED")).flat_map(str::split_whitespace) {
        if !arches.iter().any(|arch| arch == word) {
            arches.push(word.to_string());
        }
    }
    if arches.is_empty() {
        arches.push("amd64".to_string()); // (not shown)
    }
    Some(Entry {
        package: package.to_string(),
        name: set(text, "PRETTY_NAME").filter(|name| !name.trim().is_empty())?.trim().to_string(), // (not shown)
        about: super::kept_list::one_line(set(text, "SUMMARY").unwrap_or_default()),               // (not shown)
        website: set(text, "WEBSITE").filter(|url| url.starts_with("https://")).unwrap_or_default().to_string(), // (not shown)
        arches,
        releases: words("CODENAMES_SUPPORTED"), // (not shown)
        place,
    })
}

fn read(_: &str, fetched: &Path) -> Result<Vec<Entry>> {
    const FOLDER: &str = "01-main/packages/"; // (not shown)
    let mut found = Vec::new();
    each_file(fetched, &|path| path.starts_with(FOLDER), &mut |path, text| {
        found.extend(entry(&path[FOLDER.len()..], text));
    })?;
    Ok(found)
}

/// Which Debian or Ubuntu this is, as deb-get's entries ask it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct System {
    /// "debian", or "ubuntu", also for what is built on them (Linux Mint, Pop!_OS).
    id: String,
    /// The release's name ("trixie", "noble"): of the Debian or Ubuntu underneath.
    codename: String,
    /// Its number ("26.04"), of Ubuntu itself only: what is built on it counts its own.
    number: String,
}

impl System {
    /// The system this runs on.
    pub fn here() -> System {
        System::read(&crate::platform::os_release())
    }

    /// From the contents of `/etc/os-release`.
    pub fn read(os_release: &str) -> System {
        let said = |name: &str| {
            let of = |line: &str| {
                Some(line.trim().strip_prefix(name)?.strip_prefix('=')?.trim_matches(['"', '\'']).to_string())
            };
            os_release.lines().find_map(of).filter(|value| !value.is_empty())
        };
        let ubuntu = said("UBUNTU_CODENAME"); // (not shown)
        let debian = said("DEBIAN_CODENAME"); // (not shown)
        let itself = said("ID").is_some_and(|id| id == "ubuntu"); // (not shown)
        System {
            number: said("VERSION_ID").filter(|_| itself).unwrap_or_default(), // (not shown)
            id: if ubuntu.is_some() { "ubuntu" } else { "debian" }.to_string(), // (not shown)
            codename: ubuntu.or(debian).or_else(|| said("VERSION_CODENAME")).unwrap_or_default(), // (not shown)
        }
    }

    /// Which of the packages made for one release each are for this one. None where its
    /// release is not known.
    fn made_for(&self) -> Option<MadeFor> {
        let ubuntu = self.id == "ubuntu"; // (not shown)
        MadeFor::system(ubuntu, &self.codename).or_else(|| MadeFor::ubuntu(&self.number))
    }

    /// A text of an entry's with this system's own words in it.
    fn filled(&self, text: &str, arch: &str) -> String {
        text.replace("${UPSTREAM_CODENAME}", &self.codename)
            .replace("${UPSTREAM_ID}", &self.id)
            .replace("${HOST_ARCH}", arch)
    }
}

/// A processor as Debian names it.
fn debian_arch(arch: Arch) -> &'static str {
    match arch {
        Arch::X86_64 => "amd64",
        Arch::Aarch64 => "arm64",
        Arch::X86 => "i386",
        Arch::Arm32 => "armhf",
        Arch::Riscv64 => "riscv64",
    }
}

/// A package as its repository lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Listed {
    version: String,
    file: String,
    size: u64,
    sha256: String,
}

/// The newest version of `package` in a repository's list. Only one with a SHA-256, and
/// a file inside the repository.
fn newest_listed(list: &str, package: &str) -> Option<Listed> {
    let mut found: Option<Listed> = None;
    for stanza in list.split("\n\n") {
        let field = |name: &str| {
            stanza
                .lines()
                .find_map(|line| line.strip_prefix(name)?.strip_prefix(':'))
                .map(str::trim)
                .unwrap_or_default()
        };
        if field("Package") != package {
            continue;
        }
        let this = Listed {
            version: field("Version").to_string(),
            file: field("Filename").trim_start_matches("./").to_string(), // (not shown)
            size: field("Size").parse().unwrap_or(0),
            sha256: field("SHA256").to_lowercase(), // (not shown)
        };
        let whole = this.sha256.len() == 64 && this.sha256.chars().all(|c| c.is_ascii_hexdigit());
        let inside = !this.file.is_empty()
            && !this.file.starts_with('/')
            && !this.file.contains("..")
            && !this.file.contains("://");
        let newer =
            found.as_ref().is_none_or(|other| crate::version::compare_deb(&this.version, &other.version).is_gt());
        if whole && inside && !this.version.is_empty() && newer {
            found = Some(this);
        }
    }
    found
}

pub struct DebGet {
    http: Arc<dyn Http>,
    list: KeptList<Entry>,
    hosts: Hosts,
    /// Where the lists of the makers' repositories are kept, some hours each.
    dir: PathBuf,
    system: System,
    arch: Arch,
}

/// How long a maker's list of packages is used before it is read again.
const REPOSITORY_AGE: Duration = Duration::from_secs(6 * 60 * 60);
/// The most of one that is read. (Microsoft's, the longest seen, is some megabytes.)
const MOST: u64 = 128 * 1024 * 1024;

impl DebGet {
    pub fn new(http: Arc<dyn Http>, dir: PathBuf, hosts: Hosts, platform: &Platform, system: System) -> DebGet {
        let part = Part { name: "deb-get", url: LIST.to_string() }; // (not shown)
        let list = KeptList::new(http.clone(), dir.clone(), vec![part], read);
        DebGet { http, list, hosts, dir, system, arch: platform.arch }
    }

    /// Is there a package of it for this system?
    fn fits(&self, entry: &Entry) -> bool {
        let arch = debian_arch(self.arch);
        let codename = &self.system.codename;
        let placed = |text: &str| !codename.is_empty() || !text.contains("${UPSTREAM_CODENAME}"); // (not shown)
        entry.arches.iter().any(|built| built == arch || built == "all")
            && (entry.releases.is_empty() || entry.releases.contains(codename))
            && match &entry.place {
                Place::Repository { base, suite, .. } => placed(base) && placed(suite),
                Place::Project { .. } => true,
            }
    }

    fn entry(&self, key: &str) -> Result<Entry> {
        let all = self.list.all()?;
        all.iter()
            .find(|entry| entry.package == key)
            .cloned()
            .ok_or_else(|| Error::NotFound(format!("deb-get's list has nothing called \"{key}\".")))
    }

    fn summary_of(&self, entry: &Entry) -> AppSummary {
        let id = AppId::new(SourceKind::DebGet, entry.package.clone());
        let page = crate::model::source_page(&id, "").unwrap_or_default();
        let mut app = AppSummary::new(id, entry.name.clone());
        app.summary = entry.about.clone();
        app.restricted = crate::parental::speaks_of_adult_things([entry.name.as_str(), entry.about.as_str()]);
        app.homepage = if entry.website.is_empty() { page } else { entry.website.clone() };
        if let Place::Project { project, .. } = &entry.place {
            // Its project, for certain: that is where the package comes from.
            app.links.push(("source", project.clone()));
        }
        app
    }

    /// A maker's list of packages for this processor, as text.
    fn packages(&self, base: &str, suite: &str, component: &str) -> Result<String> {
        let arch = debian_arch(self.arch);
        let name: String = format!("{base} {suite} {component} {arch}")
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect();
        let kept = self.dir.join(format!("{name}.packages")); // (not shown)
        let age = std::fs::metadata(&kept).and_then(|meta| meta.modified()).ok();
        let fresh = age.is_some_and(|at| SystemTime::now().duration_since(at).is_ok_and(|age| age < REPOSITORY_AGE));
        if !fresh {
            std::fs::create_dir_all(&self.dir)?;
            let address = format!("{base}/dists/{suite}/{component}/binary-{arch}/Packages"); // (not shown)
            let fetched = self.dir.join(format!("{name}.fetched")); // (not shown)
            let packed = self
                .http
                .download_for_cache(&format!("{address}.gz"), &fetched, &mut |so_far, _| so_far < MOST) // (not shown)
                .and_then(|_| {
                    let mut text = String::new();
                    flate2::read::GzDecoder::new(std::fs::File::open(&fetched)?)
                        .take(MOST)
                        .read_to_string(&mut text)?;
                    Ok(text)
                });
            let _ = std::fs::remove_file(&fetched);
            // (A few keep the list unpacked only.)
            // A page put in its place ("back soon") is not a list with nothing in it.
            let is_list = |text: &str| text.trim().is_empty() || text.lines().any(|line| line.starts_with("Package:"));
            let had = packed.or_else(|_| self.http.get(&address)).and_then(|text| match is_list(&text) {
                true => Ok(text),
                false => Err(Error::Parse(format!("{address} is not a list of packages"))), // (not shown)
            });
            match had {
                Ok(text) => std::fs::write(&kept, text)?,
                Err(why) if age.is_none() => return Err(why),
                Err(_) => {}
            }
        }
        Ok(std::fs::read_to_string(&kept)?)
    }
}

impl Source for DebGet {
    fn kind(&self) -> SourceKind {
        SourceKind::DebGet
    }

    /// Where a `.deb` can be installed.
    fn available_on(&self, platform: &Platform) -> bool {
        platform.os == Os::Linux
            && platform
                .linux
                .as_ref()
                .is_some_and(|l| l.family == LinuxFamily::Debian && l.dpkg && !l.image && !l.ubuntu_touch)
    }

    fn search(&self, query: &str, limit: usize) -> Result<Vec<AppSummary>> {
        self.search_in_full(query, limit).map(|(hits, _)| hits)
    }

    fn search_in_full(&self, query: &str, limit: usize) -> Result<(Vec<AppSummary>, bool)> {
        let Some(all) = self.list.at_hand() else { return Ok((Vec::new(), false)) };
        let hits = best(&all, query, usize::MAX, |entry| (&entry.name, &entry.package, &entry.about, 0));
        let hits = hits.into_iter().filter(|entry| self.fits(entry)).take(limit);
        Ok((hits.map(|entry| self.summary_of(entry)).collect(), self.list.is_whole()))
    }

    fn warm_up(&self) {
        let _ = self.list.all();
    }

    fn ready(&self) -> bool {
        self.list.is_read()
    }

    /// Each entry is tried by the people who keep the list, and says what it is for.
    fn search_hits_are_final(&self) -> Option<&'static str> {
        Some(Format::Deb.label())
    }

    fn summary(&self, key: &str) -> Result<AppSummary> {
        self.entry(key).map(|entry| self.summary_of(&entry))
    }

    fn about(&self, key: &str) -> Result<Option<String>> {
        match self.entry(key)?.place {
            Place::Project { project, .. } => match super::hosts::project_at(&project) {
                Some(project) => self.hosts.about(&project),
                None => Ok(None),
            },
            Place::Repository { .. } => Ok(None),
        }
    }

    fn file_address(&self, key: &str, path: &str) -> Option<String> {
        let Place::Project { project, .. } = self.entry(key).ok()?.place else { return None };
        self.hosts.file_address(&super::hosts::project_at(&project)?, path)
    }

    fn versions(&self, keys: &[String]) -> Vec<(String, String)> {
        keys.iter().filter_map(|key| Some((key.clone(), newest(&self.releases(key).ok()?)?))).collect()
    }

    fn releases(&self, key: &str) -> Result<Vec<Release>> {
        let entry = self.entry(key)?;
        if !self.fits(&entry) {
            return Ok(Vec::new());
        }
        let arch = debian_arch(self.arch);
        match &entry.place {
            Place::Project { project, pattern } => {
                let project = super::hosts::project_at(project)
                    .ok_or_else(|| Error::NotFound(format!("\"{project}\" is not a project")))?; // (not shown)
                let releases = self.hosts.releases(&project)?;
                let looked = regex::Regex::new(&format!("(?:{})$", for_processor(pattern, self.arch))).ok(); // (not shown)
                                                                                                             // (It is looked for in the file's address, so a pattern may begin at the "/"
                                                                                                             // before its name.)
                let named = |name: &str| {
                    looked.as_ref().is_some_and(|looked| !pattern.is_empty() && looked.is_match(&format!("/{name}")))
                };
                let mine = only(releases.clone(), |name| name.ends_with(".deb") && named(name));
                // (The entry's own search did not find it: the project's packages, of
                // which the one for this processor is chosen as on the project's page.)
                let mut mine = match mine.is_empty() {
                    true => only(releases, |name| name.ends_with(".deb")),
                    false => mine,
                };
                // (On a system whose release is not known, all of them stay to choose from.)
                if let Some(this) = self.system.made_for() {
                    mine.iter_mut().for_each(|release| this.choose(&mut release.assets));
                    mine.retain(|release| !release.assets.is_empty());
                }
                Ok(mine)
            }
            Place::Repository { base, suite, component } => {
                let filled = |text: &str| self.system.filled(text, arch);
                let (base, suite, component) = (filled(base), filled(suite), filled(component));
                let list = self.packages(&base, &suite, &component)?;
                let Some(listed) = newest_listed(&list, &entry.package) else { return Ok(Vec::new()) };
                let name = listed.file.rsplit('/').next().unwrap_or_default().to_string();
                let mut info = crate::asset::classify(&name);
                if let Some(info) = info.as_mut() {
                    // The list was this processor's.
                    (info.os, info.arch) = (TargetOs::Known(Os::Linux), TargetArch::One(self.arch));
                }
                Ok(vec![Release {
                    version: listed.version,
                    published: String::new(),
                    prerelease: false,
                    downloads: None,
                    notes: String::new(),
                    assets: vec![Asset {
                        url: format!("{base}/{}", super::path_encode(&listed.file)),
                        name,
                        size: listed.size,
                        digest: Some(format!("sha256:{}", listed.sha256)),
                        info,
                        // (Whether the package sets its repository up is not in the list.
                        // Where it does, the person is asked first: see `install::package`.)
                        adds_source: None,
                        classic: false,
                    }],
                }])
            }
        }
    }
}

#[cfg(test)]
mod tests;
