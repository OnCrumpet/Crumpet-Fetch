//! Repology: the newest version of a project that any repository packages, so that
//! "out of date" can be said of a repository's or the AUR's package with some ground.
//!
//! * `GET https://repology.org/api/v1/project/{name}`: every package of the project, in
//!   every repository Repology follows, with its version and whether that is the
//!   newest (`status`).
//! * `GET https://repology.org/tools/project-by?repo={repo}&name_type=srcname&target_page=api_v1_project&name={name}`:
//!   the project a repository's package belongs to, as a redirect to the above.
//!
//! The project is the one Wikidata names, else the one a package of the app belongs
//! to. Repology asks for at most one request a second, a client named with where its
//! code is (`http::CLIENT`), and no crawling: one project, when its page is opened,
//! with the answer kept for a day. Repology states no licence for its data; its API's
//! page is linked as its terms.
//!
//! [Run against repology.org on 2026-12-13 for Firefox and Kodi.]

use super::{Credit, Ids, Known, Licence, Matched};
use crate::error::{Error, Result};
use crate::http::{url_encode, Http};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

pub const SITE: &str = "https://repology.org";
const TERMS: Licence = Licence { name: "Repology's terms", link: "https://repology.org/api" };

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Newest {
    /// Repology's name for the project.
    pub project: String,
    /// The newest version the repositories have: the one most of those marked newest
    /// agree on. Empty where none is marked newest.
    pub version: String,
    /// How many repositories package it.
    pub repositories: usize,
    /// Whether the app's own package (in the AUR, Arch, F-Droid…) is behind the newest,
    /// by Repology's word; `None` where Repology does not have that package.
    pub own_outdated: Option<bool>,
    pub credit: Credit,
}

#[derive(Deserialize)]
struct Package {
    repo: String,
    #[serde(default)]
    srcname: Option<String>,
    #[serde(default)]
    binname: Option<String>,
    version: String,
    status: String,
}

/// The repository and name a project can be found by without Wikidata: the app's
/// first package in a repository Repology follows.
pub fn guessable(known: &Known) -> Option<(String, String)> {
    known.packages.first().cloned()
}

/// Wait until a second has passed since the last request to Repology, from anywhere in
/// this program.
fn take_turn() {
    static LAST: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(at) = *last {
        let since = at.elapsed();
        let gap = Duration::from_millis(1100);
        if since < gap {
            std::thread::sleep(gap - since);
        }
    }
    *last = Some(Instant::now());
}

fn ask(http: &dyn Http, url: &str) -> Result<String> {
    if !http.fresh(url) {
        take_turn();
    }
    super::get(http, url)
}

/// The Repology project the app is, and how that was found.
pub fn project(http: &dyn Http, known: &Known, ids: &Ids) -> Result<Option<(String, Matched)>> {
    if let Some((name, matched)) = &ids.repology {
        return Ok(Some((name.clone(), *matched)));
    }
    for (repo, name) in &known.packages {
        // Arch's packages are found by the package's own name, the rest by their source's.
        let name_type = if repo == "arch" { "binname" } else { "srcname" };
        let url = format!(
            "{SITE}/tools/project-by?repo={}&name_type={name_type}&target_page=api_v1_project&name={}",
            url_encode(repo),
            url_encode(name)
        );
        if !http.fresh(&url) {
            take_turn();
        }
        let landed = match http.get_landed(&url) {
            Ok((_, landed)) => landed,
            Err(Error::NotFound(_)) => continue,
            Err(e) => return Err(e),
        };
        if let Some(project) = landed.strip_prefix(&format!("{SITE}/api/v1/project/")) {
            let project = percent_decoded(project.split(['?', '#']).next().unwrap_or(""));
            if !project.is_empty() {
                return Ok(Some((project, Matched::Package)));
            }
        }
    }
    Ok(None)
}

/// `android%3Anewpipe` is `android:newpipe`.
fn percent_decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'%' && at + 2 < bytes.len() {
            if let Some(byte) = text.get(at + 1..at + 3).and_then(|hex| u8::from_str_radix(hex, 16).ok()) {
                out.push(byte);
                at += 3;
                continue;
            }
        }
        out.push(bytes[at]);
        at += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

/// The newest version anyone packages, and whether the app's own package is behind it.
pub fn newest(http: &dyn Http, known: &Known, ids: &Ids) -> Result<Option<Newest>> {
    let Some((project, matched)) = project(http, known, ids)? else { return Ok(None) };
    let text = match ask(http, &format!("{SITE}/api/v1/project/{}", url_encode(&project))) {
        Ok(text) => text,
        Err(Error::NotFound(_)) => return Ok(None),
        Err(e) => return Err(e),
    };
    Ok(read(&text, &project, known, matched))
}

/// Repology's answer for a project.
pub fn read(text: &str, project: &str, known: &Known, matched: Matched) -> Option<Newest> {
    let packages: Vec<Package> = serde_json::from_str(text).ok()?;
    if packages.is_empty() {
        return None;
    }
    let mut counted: Vec<(&str, usize)> = Vec::new();
    // A project only one repository has is "unique" there: newest all the same.
    for package in packages.iter().filter(|package| package.status == "newest" || package.status == "unique") {
        match counted.iter_mut().find(|(version, _)| *version == package.version) {
            Some((_, count)) => *count += 1,
            None => counted.push((&package.version, 1)),
        }
    }
    counted.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    let mut repositories: Vec<&str> = packages.iter().map(|package| package.repo.as_str()).collect();
    repositories.sort();
    repositories.dedup();
    // Packaged by one repository only: there is nothing to compare with.
    if repositories.len() < 2 {
        return None;
    }
    let own_outdated = known.packages.iter().find_map(|(repo, name)| {
        let package = packages.iter().find(|package| {
            package.repo == *repo
                && (package.srcname.as_deref() == Some(name.as_str())
                    || package.binname.as_deref() == Some(name.as_str()))
        })?;
        match package.status.as_str() {
            "outdated" | "legacy" => Some(true),
            "newest" | "unique" | "devel" | "rolling" => Some(false),
            _ => None,
        }
    });
    Some(Newest {
        project: project.to_string(),
        version: counted.first().map(|(version, _)| version.to_string()).unwrap_or_default(),
        repositories: repositories.len(),
        own_outdated,
        credit: Credit::new("Repology", format!("{SITE}/project/{}/versions", url_encode(project)), TERMS, matched),
    })
}
