//! Mods for Kerbal Space Program, from the list of CKAN, the program its players install them
//! with (<https://github.com/KSP-CKAN/CKAN-meta>): a file for each version of each mod, with
//! where its download is, its SHA-256, the versions of the game it is for, what it needs and
//! can't be with, and which of its files go where (see [`crate::addons::kerbal`]).
//!
//! \[Read on 2026-12-29: the list is under CC0, which gives up every right in it, "including
//! without limitation commercial purposes".\]
//!
//! **Only what is on GitHub.** The list says where each mod is, and that decides who is asked:
//! * SpaceDock (<https://spacedock.info/privacy>, read on 2026-12-29) says that copies of what
//!   is there are "allowed only for private use" and not for earning money. It is not asked.
//! * CurseForge is closed to other programs, and the Internet Archive and people's own Dropbox
//!   folders are no place to send everybody to. None of them is asked.
//!
//! A mod that needs one that can only be had there can't be put in from here either, nor one
//! whose files go beside the game's own program.
//!
//! * `GET codeload.github.com/KSP-CKAN/CKAN-meta/tar.gz/refs/heads/master`, some 5.5 MB, once
//!   a day at the most, and only where the game's page or a mod's is opened, or where the
//!   game is named in a search. CKAN's own program fetches the same. It unpacks to 52 MB,
//!   of which about 2 MB are kept: for each mod, the newest version that is for the game as
//!   it is now. \[Asked on 2026-12-29: 31,887 versions of 3,997 mods. 2,422 have one for
//!   1.12, 1,393 of them on GitHub, and 1,171 can be put in with all they need.\]

use super::{nothing_there, OneList, NOT_FROM_HERE};
use crate::addons::kerbal::{can_follow, one_or_many, Install, MadeFor, Rule};
use crate::addons::{games, Package, Place};
use crate::error::{Error, Result};
use crate::http::Http;
use crate::library::now_unix;
use crate::model::{AppId, AppSummary};
use crate::told::Told;
use crate::version::compare_deb;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Read;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

const LIST: &str = "https://codeload.github.com/KSP-CKAN/CKAN-meta/tar.gz/refs/heads/master"; // (not shown)
const HOST: &str = "https://codeload.github.com/"; // (not shown)
const FROM: &str = "https://github.com/"; // (not shown)

/// The game as it is now: 1.12.5 came out in January 2023, and nobody works on it any more.
const GAME: &str = "1.12.5"; // (not shown)

/// Whose a mod is, in its key: CKAN has one name for each.
const CKAN: &str = "ckan"; // (not shown)

/// How old the list may be, in seconds.
const FRESH: u64 = 24 * 60 * 60;
/// How long after a try that failed the list is not asked for again, in seconds: each caller
/// would otherwise wait for a download of its own, up to five minutes. Without an old list to go by
/// the wait is short, for the person is looking at an error, and may have mended what was wrong.
const AGAIN: u64 = 15 * 60;
const AGAIN_WITHOUT: u64 = 60;
/// The most that is fetched, that it may unpack to, and that one file of it may be.
const MOST_FETCHED: u64 = 64 << 20;
const MOST_UNPACKED: u64 = 512 << 20;
const MOST_IN_ONE: u64 = 4 << 20;

/// Another mod, as one names it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Named {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    name: String,
    /// Any one of these, where it is not one by name.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    any_of: Vec<Named>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    min_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    max_version: Option<String>,
}

impl Named {
    fn says_a_version(&self) -> bool {
        self.version.is_some() || self.min_version.is_some() || self.max_version.is_some()
    }

    fn takes(&self, version: &str) -> bool {
        let is = |bound: &Option<String>, wrong: Ordering| {
            bound.as_ref().is_none_or(|bound| compare_deb(version, bound) != wrong)
        };
        self.version.as_ref().is_none_or(|exactly| compare_deb(version, exactly) == Ordering::Equal)
            && is(&self.min_version, Ordering::Less)
            && is(&self.max_version, Ordering::Greater)
    }
}

/// One version of a mod, as CKAN writes it.
#[derive(Deserialize)]
struct Written {
    identifier: String,
    name: String,
    #[serde(default, rename = "abstract")]
    about: String,
    #[serde(default, deserialize_with = "one_or_many")]
    author: Vec<String>,
    #[serde(default, deserialize_with = "one_or_many")]
    license: Vec<String>,
    version: String,
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    release_status: Option<String>,
    #[serde(default, deserialize_with = "one_or_many")]
    download: Vec<String>,
    #[serde(default)]
    download_size: Option<u64>,
    #[serde(default)]
    download_hash: Option<Sums>,
    #[serde(default)]
    ksp_version: Option<String>,
    #[serde(default)]
    ksp_version_min: Option<String>,
    #[serde(default)]
    ksp_version_max: Option<String>,
    #[serde(default)]
    ksp_version_strict: bool,
    #[serde(default)]
    install: Vec<Rule>,
    #[serde(default)]
    depends: Vec<Named>,
    #[serde(default)]
    conflicts: Vec<Named>,
    #[serde(default)]
    provides: Vec<String>,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    resources: Links,
}

#[derive(Deserialize)]
struct Sums {
    #[serde(default)]
    sha256: Option<String>,
}

#[derive(Default, Deserialize)]
struct Links {
    #[serde(default)]
    homepage: Option<serde_json::Value>,
    #[serde(default)]
    repository: Option<serde_json::Value>,
}

/// A mod in the version that is offered here, as it is kept.
#[derive(Clone, Serialize, Deserialize)]
struct Mod {
    id: String,
    name: String,
    about: String,
    authors: String,
    license: String,
    version: String,
    url: String,
    size: Option<u64>,
    sha256: Option<String>,
    page: String,
    downloads: u64,
    library: bool,
    made_for: MadeFor,
    rules: Vec<Rule>,
    depends: Vec<Named>,
    conflicts: Vec<Named>,
    provides: Vec<String>,
    /// Which mods it is put in with, and which it can't be with, whichever of the two says
    /// so. (Found out once all of the list is read.)
    #[serde(default)]
    needs: Vec<Need>,
    #[serde(default)]
    against: Vec<String>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Need {
    id: String,
    /// In which version at least, if any won't do.
    version: String,
    /// Others that do as well.
    instead: Vec<String>,
}

/// The list, as it is kept.
#[derive(Default, Serialize, Deserialize)]
struct List {
    /// When it was fetched.
    at: u64,
    /// What can be put in from here, the most downloaded first.
    mods: Vec<Mod>,
    /// What CKAN has besides.
    others: HashSet<String>,
}

impl Written {
    fn made_for(&self) -> MadeFor {
        let said = |version: &Option<String>| version.clone().filter(|version| version != "any");
        let both = said(&self.ksp_version);
        MadeFor {
            from: both.clone().or_else(|| said(&self.ksp_version_min)),
            to: both.or_else(|| said(&self.ksp_version_max)),
            strict: self.ksp_version_strict,
        }
    }

    /// As it is offered here. None for what isn't.
    fn offered(self) -> Option<Mod> {
        let made_for = self.made_for();
        let finished = self.release_status.as_deref().is_none_or(|status| status == "stable");
        // (A paid expansion of the game's is on the list as well, and has nothing to fetch.)
        let is_a_mod = self.kind.as_deref().is_none_or(|kind| kind == "package");
        if !finished || !is_a_mod || !made_for.fits(GAME) {
            return None;
        }
        let url = self.download.iter().find(|url| url.starts_with(FROM) && !url.contains(char::is_whitespace))?;
        let rules = if self.install.is_empty() { vec![Rule::usual(&self.identifier)] } else { self.install };
        if !can_follow(&rules) {
            return None;
        }
        let whole = |sum: &String| sum.len() == 64 && sum.chars().all(|c| c.is_ascii_hexdigit());
        let page = [self.resources.repository, self.resources.homepage].into_iter().flatten();
        let page = page.filter_map(|page| Some(page.as_str()?.to_string())).find(|page| page.starts_with("https://"));
        Some(Mod {
            url: url.clone(),
            size: self.download_size.filter(|size| *size > 0),
            sha256: self.download_hash.and_then(|sums| sums.sha256).filter(whole).map(|sum| sum.to_ascii_lowercase()),
            page: page.unwrap_or_default(),
            downloads: 0,
            library: self.tags.iter().any(|tag| tag == "library"), // (not shown)
            made_for,
            rules,
            depends: self.depends,
            conflicts: self.conflicts,
            provides: self.provides,
            needs: Vec::new(),
            against: Vec::new(),
            id: self.identifier,
            name: self.name,
            about: self.about,
            authors: self.author.join(", "),
            license: self.license.join(", "),
            version: self.version,
        })
    }
}

/// Which mods there are to choose from, by their names and by what they say they stand for.
struct Choice<'a> {
    mods: &'a BTreeMap<String, Mod>,
    stands_for: HashMap<&'a str, Vec<&'a Mod>>,
    /// How many mods need one by its own name.
    named: HashMap<&'a str, usize>,
}

impl<'a> Choice<'a> {
    fn of(mods: &'a BTreeMap<String, Mod>) -> Choice<'a> {
        let mut stands_for: HashMap<&str, Vec<&Mod>> = HashMap::new();
        let mut named: HashMap<&str, usize> = HashMap::new();
        for one in mods.values() {
            for need in &one.depends {
                *named.entry(&need.name).or_default() += 1;
            }
            for name in &one.provides {
                stands_for.entry(name).or_default().push(one);
            }
        }
        for some in stands_for.values_mut() {
            some.sort_by_key(|one| std::cmp::Reverse(one.downloads));
        }
        Choice { mods, stands_for, named }
    }

    /// Those that `named` can mean: the one of that name, and those that stand for it, the
    /// most downloaded before the others.
    fn meant(&self, named: &Named) -> Vec<&'a Mod> {
        if !named.any_of.is_empty() {
            return named.any_of.iter().flat_map(|one| self.meant(one)).collect();
        }
        let by_name = self.mods.get(&named.name).filter(|one| named.takes(&one.version));
        // (What stands for another has versions of its own, which say nothing here.)
        let others = self.stands_for.get(named.name.as_str()).filter(|_| !named.says_a_version());
        by_name.into_iter().chain(others.into_iter().flatten().copied()).collect()
    }

    /// Does `one` say that it can't be with `other`? (CKAN lets a mod be against what it
    /// stands for itself: that is how it says that there may be only one of them.)
    fn says_against(&self, one: &Mod, other: &Mod) -> bool {
        one.id != other.id
            && one.conflicts.iter().any(|named| self.meant(named).iter().any(|meant| meant.id == other.id))
    }

    /// The one that is put in for a need of `one`'s: of several, the one that the most mods
    /// name.
    fn for_need(&self, one: &Mod, need: &Named) -> Option<Need> {
        let mut meant = self.meant(need);
        meant.retain(|other| !self.says_against(one, other) && !self.says_against(other, one));
        meant.sort_by_key(|other| std::cmp::Reverse(self.named.get(other.id.as_str())));
        // (One that needs itself, by what it stands for, needs nothing.)
        let found = meant.iter().find(|other| other.id == one.id).or(meant.first())?;
        let at_least = need.min_version.clone().or_else(|| need.version.clone());
        Some(Need {
            id: found.id.clone(),
            version: at_least.unwrap_or_default(),
            instead: meant.iter().filter(|other| other.id != found.id).map(|other| other.id.clone()).collect(),
        })
    }
}

/// Everything that can be put in from here, in the files of the list.
fn read(packed: &[u8], at: u64) -> Result<List> {
    let broken = |e: std::io::Error| Error::Parse(e.to_string());
    let plain = flate2::read::GzDecoder::new(packed).take(MOST_UNPACKED);
    let mut newest: BTreeMap<String, Mod> = BTreeMap::new();
    let mut others: HashSet<String> = HashSet::new();
    let mut counts: HashMap<String, u64> = HashMap::new();
    for entry in tar::Archive::new(plain).entries().map_err(broken)? {
        let entry = entry.map_err(broken)?;
        let path = entry.path().map_err(broken)?.to_string_lossy().into_owned();
        let is_a_version = path.ends_with(".ckan"); // (not shown)
        if !is_a_version && !path.ends_with("/download_counts.json") {
            // (not shown)
            continue;
        }
        let mut text = Vec::new();
        entry.take(MOST_IN_ONE).read_to_end(&mut text).map_err(broken)?;
        if !is_a_version {
            counts = serde_json::from_slice(&text).unwrap_or_default();
            continue;
        }
        // (One that can't be read is left out, and the others are there all the same.)
        let Ok(written) = serde_json::from_slice::<Written>(&text) else { continue };
        others.insert(written.identifier.clone());
        let Some(one) = written.offered() else { continue };
        let newer = newest.get(&one.id).is_none_or(|known| compare_deb(&one.version, &known.version).is_gt());
        if newer {
            newest.insert(one.id.clone(), one);
        }
    }
    for one in newest.values_mut() {
        one.downloads = counts.get(&one.id).copied().unwrap_or(0);
    }
    // What needs something that can't be had here can't be had either, and so on.
    loop {
        let choice = Choice::of(&newest);
        let without: Vec<String> = newest
            .values()
            .filter(|one| one.depends.iter().any(|need| choice.for_need(one, need).is_none()))
            .map(|one| one.id.clone())
            .collect();
        if without.is_empty() {
            break;
        }
        newest.retain(|id, _| !without.contains(id));
    }
    let choice = Choice::of(&newest);
    let mut against: HashMap<String, Vec<String>> = HashMap::new();
    for one in newest.values() {
        for other in one.conflicts.iter().flat_map(|named| choice.meant(named)).filter(|other| other.id != one.id) {
            against.entry(one.id.clone()).or_default().push(other.id.clone());
            against.entry(other.id.clone()).or_default().push(one.id.clone());
        }
    }
    let mut mods: Vec<Mod> = newest
        .values()
        .map(|one| {
            let mut one = one.clone();
            one.needs = one.depends.iter().filter_map(|need| choice.for_need(&one, need)).collect();
            one.needs.retain(|need| need.id != one.id);
            one.against = against.remove(&one.id).unwrap_or_default();
            one.against.sort();
            one.against.dedup();
            one
        })
        .collect();
    mods.sort_by_key(|one| (one.library, std::cmp::Reverse(one.downloads)));
    // One whose needs, or theirs, can't be with each other could not be put in to its end.
    let mut whole: HashSet<String> = HashSet::new();
    {
        let by_id: HashMap<&str, &Mod> = mods.iter().map(|one| (one.id.as_str(), one)).collect();
        for one in &mods {
            let mut with: Vec<&Mod> = vec![one];
            let mut at = 0;
            while let Some(next) = with.get(at) {
                for need in next.needs.iter().filter_map(|need| by_id.get(need.id.as_str())) {
                    if !with.iter().any(|known| known.id == need.id) {
                        with.push(need);
                    }
                }
                at += 1;
            }
            if !with.iter().any(|a| with.iter().any(|b| a.against.contains(&b.id))) {
                whole.insert(one.id.clone());
            }
        }
    }
    mods.retain(|one| whole.contains(&one.id));
    others.retain(|id| !whole.contains(id));
    match mods.is_empty() {
        true => Err(Error::Parse("CKAN's list has nothing in it.".to_string())),
        false => Ok(List { at, mods, others }),
    }
}

pub(super) struct Kerbal {
    http: Arc<dyn Http>,
    /// Where the list is kept from one time to the next.
    kept: Option<PathBuf>,
    last: Mutex<Option<Arc<List>>>,
    /// When the last try to fetch it failed, and what was said.
    failed: Mutex<Option<(u64, String)>>,
}

fn id_of(identifier: &str) -> AppId {
    games::on_the_list(games::with(games::Site::Ckan), CKAN, identifier)
}

impl Mod {
    fn shown(&self) -> AppSummary {
        let mut app = AppSummary::new(id_of(&self.id), &self.name);
        app = super::made_for(app, games::with(games::Site::Ckan), "CKAN");
        app.summary = self.about.clone();
        app.author = self.authors.clone();
        app.version = Some(self.version.clone());
        app.downloads = Some(self.downloads).filter(|count| *count > 0);
        app.homepage = self.page.clone();
        app.license = Some(self.license.clone()).filter(|license| !license.is_empty());
        app.restricted = crate::parental::speaks_of_adult_things([self.name.as_str(), self.about.as_str()]);
        app
    }
}

impl Kerbal {
    pub(super) fn new(http: Arc<dyn Http>, kept: Option<PathBuf>) -> Kerbal {
        Kerbal { http, kept, last: Mutex::default(), failed: Mutex::default() }
    }

    /// The list from the disk, whatever its age.
    fn on_disk(&self) -> Option<Arc<List>> {
        let list: List = serde_json::from_slice(&std::fs::read(self.kept.as_ref()?).ok()?).ok()?;
        (!list.mods.is_empty()).then(|| Arc::new(list))
    }

    /// The list, no older than a day where it can be fetched. (Whoever asks meanwhile waits
    /// for the one that is on its way.)
    fn list(&self) -> Result<Arc<List>> {
        let mut last = self.last.lock().unwrap_or_else(|gone| gone.into_inner());
        if last.is_none() {
            *last = self.on_disk();
        }
        let now = now_unix();
        if let Some(list) = last.as_ref().filter(|list| list.at <= now && now - list.at < FRESH) {
            return Ok(list.clone());
        }
        let mut failed = self.failed.lock().unwrap_or_else(|gone| gone.into_inner());
        let wait = if last.is_some() { AGAIN } else { AGAIN_WITHOUT };
        if let Some((_, why)) = failed.as_ref().filter(|(at, _)| *at <= now && now - at < wait) {
            return last.clone().ok_or_else(|| Error::Network(why.clone()));
        }
        let fetched = self.http.get_only_now(LIST, &|url| url.starts_with(HOST), MOST_FETCHED);
        match fetched.and_then(|packed| read(&packed, now)) {
            Ok(list) => {
                if let Some(kept) = &self.kept {
                    // (Not kept, it is fetched again the next time.)
                    let _ = serde_json::to_vec(&list).map(|text| crate::library::write_private(kept, &text));
                }
                let list = Arc::new(list);
                *last = Some(list.clone());
                *failed = None;
                Ok(list)
            }
            // (An old one is better than none.)
            Err(e) => {
                *failed = Some((now_unix(), e.to_string()));
                last.clone().ok_or(e)
            }
        }
    }
}

impl OneList for Kerbal {
    fn all(&self) -> Result<Vec<AppSummary>> {
        Ok(self.list()?.mods.iter().map(Mod::shown).collect())
    }

    fn known(&self) -> Vec<AppSummary> {
        // (Not waited for while it is being fetched.)
        let Ok(mut last) = self.last.try_lock() else { return Vec::new() };
        if last.is_none() {
            *last = self.on_disk();
        }
        last.as_ref().map(|list| list.mods.iter().map(Mod::shown).collect()).unwrap_or_default()
    }

    fn version(&self, _: &str, name: &str) -> Option<String> {
        self.list().ok()?.mods.iter().find(|one| one.id == name).map(|one| one.version.clone())
    }

    fn package(&self, id: AppId, whose: &str, name: &str, wanted: Option<&str>) -> Result<Package> {
        let list = self.list()?;
        let Some(one) = list.mods.iter().find(|one| whose == CKAN && one.id == name) else {
            if whose == CKAN && list.others.contains(name) {
                return Err(Told::new(NOT_FROM_HERE)
                    .detail(
                        "It has no version for today's Kerbal Space Program that Crumpet Market can fetch and put in \
                         with all it needs. CKAN, the program for this game's mods, may have it.",
                    )
                    .into());
            }
            return Err(nothing_there(&id));
        };
        super::only_the_newest(wanted, &one.version)?;
        Ok(Package {
            id,
            name: one.name.clone(),
            version: one.version.clone(),
            url: one.url.clone(),
            file_name: format!("{}.zip", one.id),
            size: one.size,
            sha256: one.sha256.clone(),
            place: Place::Kerbal(Install {
                rules: one.rules.clone(),
                made_for: one.made_for.clone(),
                conflicts: one.against.iter().map(|other| id_of(other)).collect(),
                instead: one
                    .needs
                    .iter()
                    .flat_map(|need| need.instead.iter().map(|other| (id_of(&need.id), id_of(other))))
                    .collect(),
            }),
            needs: one.needs.iter().map(|need| (id_of(&need.id), need.version.clone())).collect(),
            others: Vec::new(),
        })
    }

    fn about(&self, _: &str, _: &str) -> Result<Option<String>> {
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering as Counted};

    /// CKAN's list, made of these files.
    fn packed(files: &[(&str, &str)]) -> Vec<u8> {
        let gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        let mut tar = tar::Builder::new(gz);
        for (path, text) in files {
            let mut header = tar::Header::new_gnu();
            header.set_size(text.len() as u64);
            header.set_mode(0o644);
            tar.append_data(&mut header, format!("CKAN-meta-master/{path}"), text.as_bytes()).unwrap();
        }
        tar.into_inner().unwrap().finish().unwrap()
    }

    /// One version of a mod, with `more` of what CKAN writes.
    fn one(id: &str, version: &str, host: &str, more: &str) -> (String, String) {
        let text = format!(
            r#"{{"spec_version":"v1.4","identifier":"{id}","name":"The {id}","abstract":"About {id}","author":"ann","license":"MIT",
            "version":"{version}","download":["https://spacedock.info/x","https://{host}/{id}-{version}.zip"],"download_size":7,
            "download_hash":{{"sha1":"0","sha256":"B466B1DEE2CCF33EF0A35156F2BE8F159120335E39F7F987D00602DFE32750AA"}},{more}
            "resources":{{"repository":"https://github.com/ann/{id}"}}}}"#
        );
        (format!("{id}/{id}-{version}.ckan"), text)
    }

    const NOW: &str = r#""ksp_version":"1.12.3","#;

    fn list(files: Vec<(String, String)>) -> List {
        let mut files: Vec<(&str, &str)> = files.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        files.push(("download_counts.json", r#"{"A":5,"B":90,"C":7,"D":8}"#));
        files.push(("A/broken.ckan", "{"));
        read(&packed(&files), 1).unwrap()
    }

    fn ids(list: &List) -> Vec<&str> {
        list.mods.iter().map(|one| one.id.as_str()).collect()
    }

    fn with(more: &str) -> String {
        format!("{NOW}{more},")
    }

    #[test]
    fn the_newest_version_that_is_for_the_game_and_on_github_is_offered() {
        let gh = "github.com";
        let found = list(vec![
            one("A", "1.9", gh, NOW),
            one("A", "1.10", gh, NOW),
            one("A", "2.0", gh, r#""ksp_version_max":"1.11","#),
            one("A", "3.0", gh, &with(r#""release_status":"testing""#)),
            one("B", "1", gh, r#""ksp_version_min":"1.8","tags":["library"],"#),
            one("C", "1", "spacedock.info", NOW),
            one("D", "1", gh, &with(r#""install":[{"file":"d.exe","install_to":"GameRoot"}]"#)),
            one("E", "1", "github.com.example", NOW),
            one("F", "1", gh, &with(r#""kind":"dlc""#)),
        ]);
        // The library last, though it is downloaded the most.
        assert_eq!(ids(&found), ["A", "B"]);
        assert_eq!((found.mods[0].version.as_str(), found.mods[0].downloads), ("1.10", 5));
        assert_eq!(found.mods[0].url, "https://github.com/A-1.10.zip");
        let mut others: Vec<_> = found.others.iter().map(String::as_str).collect();
        others.sort();
        assert_eq!(others, ["C", "D", "E", "F"]);
    }

    #[test]
    fn what_a_mod_needs_and_cannot_be_with_is_found_out() {
        let gh = "github.com";
        let found = list(vec![
            // By name and version; by what two stand for; and any one of some.
            one(
                "A",
                "1",
                gh,
                &with(
                    r#""depends":[{"name":"B","min_version":"2.0"},{"name":"Skies"},{"any_of":[{"name":"No"},{"name":"B"}]}]"#,
                ),
            ),
            one("B", "2.1", gh, NOW),
            one("C", "1", gh, &with(r#""provides":["Skies"],"conflicts":[{"name":"Skies"}]"#)),
            one(
                "D",
                "1",
                gh,
                &with(r#""provides":["Skies"],"conflicts":[{"name":"Skies"},{"name":"B","max_version":"1"}]"#),
            ),
            // One that needs too new a version, and one that needs that one.
            one("G", "1", gh, &with(r#""depends":[{"name":"B","min_version":"3"}]"#)),
            one("H", "1", gh, &with(r#""depends":[{"name":"G"}]"#)),
            // One that needs two that can't be with each other.
            one("I", "1", gh, &with(r#""depends":[{"name":"A"},{"name":"C"},{"name":"J"}]"#)),
            one("J", "1", gh, &with(r#""conflicts":[{"name":"B"}]"#)),
        ]);
        assert!(found.others.contains("I"));
        assert_eq!(ids(&found), ["B", "D", "C", "A", "J"]);
        let a = found.mods.iter().find(|one| one.id == "A").unwrap();
        let needs: Vec<_> = a.needs.iter().map(|need| (need.id.as_str(), need.version.as_str())).collect();
        assert_eq!(needs, [("B", "2.0"), ("C", ""), ("B", "")], "the one that others name");
        assert_eq!(a.needs[1].instead, ["D"]);
        let against = |id: &str| found.mods.iter().find(|one| one.id == id).unwrap().against.clone();
        // (B is newer than what D can't be with.)
        assert_eq!((against("C"), against("D"), against("B")), (vec!["D".into()], vec!["C".into()], vec!["J".into()]));
    }

    struct Ckan(Vec<u8>, AtomicUsize);
    impl Http for Ckan {
        fn get(&self, url: &str) -> Result<String> {
            panic!("{url}")
        }
        fn get_only_now(&self, url: &str, fits: &dyn Fn(&str) -> bool, _: u64) -> Result<Vec<u8>> {
            assert!(url == LIST && fits(url) && !fits("https://example.org/"));
            self.1.fetch_add(1, Counted::Relaxed);
            if self.0.is_empty() {
                Err(Error::Network("no route".into()))
            } else {
                Ok(self.0.clone())
            }
        }
        fn download(
            &self,
            _: &str,
            _: &std::path::Path,
            _: &mut dyn FnMut(u64, Option<u64>) -> bool,
        ) -> Result<String> {
            Err(Error::Cancelled)
        }
    }

    #[test]
    fn the_list_is_fetched_once_a_day_and_never_for_a_search_of_every_game() {
        let folder = std::env::temp_dir().join(format!("crumpet-ckan-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let kept = folder.join("ckan.json");
        let (path, text) = one("A", "1", "github.com", NOW);
        let web = Arc::new(Ckan(packed(&[(&path, &text)]), AtomicUsize::new(0)));
        let asked = || web.1.load(Counted::Relaxed);
        let kerbal = || Kerbal::new(web.clone(), Some(kept.clone()));
        let source = kerbal();
        assert!(source.known().is_empty() && asked() == 0);
        assert_eq!(source.all().unwrap()[0].name, "The A");
        assert_eq!((source.version("ckan", "A").as_deref(), asked()), (Some("1"), 1));
        // The next start of the app has it from the disk, and an old one is fetched anew.
        assert_eq!((kerbal().known().len(), kerbal().all().unwrap().len(), asked()), (1, 1, 1));
        let old = std::fs::read_to_string(&kept).unwrap().replacen(&format!("{}", now_unix() / 1000), "1000000", 1);
        std::fs::write(&kept, &old).unwrap();
        assert_eq!((kerbal().all().unwrap().len(), asked()), (1, 2));
        // Without a network the old one still does; without either it is said.
        std::fs::write(&kept, &old).unwrap();
        let offline = Arc::new(Ckan(Vec::new(), AtomicUsize::new(0)));
        assert_eq!(Kerbal::new(offline.clone(), Some(kept.clone())).all().unwrap().len(), 1);
        assert!(Kerbal::new(offline, None).all().is_err());
        // A try that failed is not made again by each that asks, but a while later it is.
        let offline = Arc::new(Ckan(Vec::new(), AtomicUsize::new(0)));
        let tried = || offline.1.load(Counted::Relaxed);
        for (kept, wait) in [(Some(kept.clone()), AGAIN), (None, AGAIN_WITHOUT)] {
            let before = tried();
            let source = Kerbal::new(offline.clone(), kept.clone());
            let ask = || (0..3).filter(|_| source.all().is_ok()).count();
            assert_eq!((ask(), tried() - before), (if kept.is_some() { 3 } else { 0 }, 1));
            assert_eq!(source.all().is_ok(), source.version("ckan", "A").is_some());
            source.failed.lock().unwrap().as_mut().unwrap().0 -= wait;
            ask();
            assert_eq!(tried() - before, 2);
        }

        let package = |name: &str| kerbal().package(id_of(name), "ckan", name, None);
        let a = package("A").unwrap();
        assert_eq!(a.sha256.as_deref(), Some("b466b1dee2ccf33ef0a35156f2be8f159120335e39f7f987d00602dfe32750aa"));
        let Place::Kerbal(install) = a.place else { panic!() };
        assert_eq!((install.rules, install.made_for.said()), (vec![Rule::usual("A")], "1.12.3".to_string()));
        assert!(matches!(package("Unheard"), Err(Error::NotFound(_))));
        let _ = std::fs::remove_dir_all(&folder);
    }
}
