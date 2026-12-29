//! How hard it is to delete an account at a service, and where that is done, from
//! JustDeleteMe.
//!
//! * `GET https://raw.githubusercontent.com/jdm-contrib/jdm/master/_data/sites.json`:
//!   every service it lists, with its websites, how hard it is and the page to do it on.
//!   Fetched whole and searched here (see `super::lists`).
//!
//! MIT, with credit. A website it does not list is one it knows nothing of.
//!
//! [Read on 2026-12-29: 2,721 services.]

use super::lists::List;
use super::{service, Credit, Matched, MIT};
use crate::error::Result;
use crate::http::Http;
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const API: &str = "https://raw.githubusercontent.com/jdm-contrib/jdm/master/_data/sites.json";
static LIST: List = List::new("leaving", API);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Leaving {
    /// The website it is of.
    pub site: String,
    pub difficulty: Difficulty,
    /// The service's own page for deleting an account.
    pub link: String,
    pub credit: Credit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Difficulty {
    Easy,
    /// It takes some extra steps.
    Medium,
    /// Only by writing to the service.
    Hard,
    /// Only for people in some places (where the law asks for it).
    Limited,
    Impossible,
}

#[derive(Serialize, Deserialize)]
struct Said {
    #[serde(default)]
    url: String,
    difficulty: Difficulty,
    #[serde(default)]
    domains: Vec<String>,
}

fn read(text: &str) -> Option<Vec<Said>> {
    // One at a time: an entry of a kind not known here does not lose the rest.
    let all: Vec<serde_json::Value> = serde_json::from_str(text).ok()?;
    let read: Vec<Said> = all
        .into_iter()
        .filter_map(|one| serde_json::from_value::<Said>(one).ok())
        .filter(|one| !one.domains.is_empty())
        .collect();
    (!read.is_empty()).then_some(read)
}

pub fn fetch(http: &dyn Http, dir: &Path, now: u64, site: &(String, Matched)) -> Result<Option<Leaving>> {
    let (host, matched) = site;
    let list = LIST.get(http, dir, now, read)?;
    Ok(service::climb(host).into_iter().find_map(|at| {
        let said = list.iter().find(|one| {
            one.domains.iter().any(|domain| domain.strip_prefix("www.").unwrap_or(domain).eq_ignore_ascii_case(at))
        })?;
        Some(Leaving {
            site: at.to_string(),
            difficulty: said.difficulty,
            link: Some(said.url.clone()).filter(|url| url.starts_with("https://")).unwrap_or_default(),
            credit: Credit::new("JustDeleteMe", "https://justdeleteme.xyz/", MIT, *matched),
        })
    }))
}
