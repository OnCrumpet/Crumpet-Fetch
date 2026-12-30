//! Whether an Android app's file is what its published code makes, from the log of
//! IzzyOnDroid, which builds apps again from their code and compares.
//!
//! * `GET https://codeberg.org/IzzyOnDroid/rbtlog/raw/branch/izzy/log/logs/{app}.json`:
//!   each version it built, the SHA-256 of the file the app's makers published, and whether
//!   its own came out the same, byte for byte. 404 for an app it never built. AGPL-3.0.
//!
//! Only told of the very file on offer, by its SHA-256: F-Droid's own build of the same
//! version is another file. An app that is not in the log was not tried, which says
//! nothing of it.
//!
//! [Read from codeberg.org on 2026-12-29 for Aurora Store.]

use super::{Apk, Credit, Matched, AGPL_3};
use crate::error::{Error, Result};
use crate::http::Http;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const LOGS: &str = "https://codeberg.org/IzzyOnDroid/rbtlog/raw/branch/izzy/log/logs";
const PAGES: &str = "https://codeberg.org/IzzyOnDroid/rbtlog/src/branch/izzy/log/logs";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rebuilt {
    /// Built again, it came out the same as the file on offer.
    pub same: bool,
    /// The version, and the day it was last built.
    pub version: String,
    pub date: String,
    pub credit: Credit,
}

#[derive(Deserialize)]
struct Log {
    #[serde(default)]
    tags: BTreeMap<String, Vec<Build>>,
}

#[derive(Deserialize)]
struct Build {
    #[serde(default)]
    version_name: Option<String>,
    #[serde(default)]
    timestamp: i64,
    /// Not there where the build itself failed, which says nothing of the file.
    #[serde(default)]
    reproducible: Option<bool>,
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    upstream_signed_apk_sha256: Option<String>,
}

pub fn fetch(http: &dyn Http, apk: &Apk) -> Result<Option<Rebuilt>> {
    let Some(sha256) = &apk.sha256 else { return Ok(None) };
    let package = match &apk.package {
        Some(package) => Some(package.clone()),
        None => crate::apk::contents_at(http, &apk.url, apk.size, Some(sha256))?.map(|contents| contents.package),
    };
    let Some(package) = package else { return Ok(None) };
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_');
    if package.is_empty() || package.starts_with('.') || !package.chars().all(plain) {
        return Ok(None);
    }
    let url = format!("{LOGS}/{package}.json");
    // (Not kept beside other answers: up to a megabyte, of which one line is read.)
    let text = match super::waiting(http, &url) {
        true => Err(Error::RateLimited { source: "Codeberg", hint: String::new() }), // (not shown)
        false => http.get_private(&url),
    };
    let log: Log = match text {
        Ok(text) => serde_json::from_str(&text)?,
        Err(Error::NotFound(_)) => return Ok(None),
        Err(e) => return Err(e),
    };
    let same_file = |build: &Build| {
        build.upstream_signed_apk_sha256.as_deref().is_some_and(|theirs| theirs.eq_ignore_ascii_case(sha256))
    };
    let mut builds: Vec<Build> = log.tags.into_values().flatten().filter(same_file).collect();
    builds.retain(|build| build.error.is_none() && build.reproducible.is_some());
    // The same by any of its builds is the same: one may have been made with the wrong
    // tools, but none comes out the same by chance.
    builds.sort_by_key(|build| (build.reproducible, build.timestamp));
    Ok(builds.pop().map(|build| Rebuilt {
        same: build.reproducible == Some(true),
        version: build.version_name.unwrap_or_default(),
        date: crate::model::date_from_unix(build.timestamp),
        credit: Credit::new("IzzyOnDroid", format!("{PAGES}/{package}.json"), AGPL_3, Matched::File),
    }))
}
