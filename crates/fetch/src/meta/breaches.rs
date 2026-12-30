//! Leaks of a service's accounts, from Have I Been Pwned's list of breaches.
//!
//! * `GET https://haveibeenpwned.com/api/v3/breaches`: every breach it holds, with the
//!   website it was of, when, how many accounts and which kinds of data. No key. Fetched
//!   whole and searched here (see `super::lists`): Have I Been Pwned is told neither
//!   which app is looked at nor anybody's address.
//!
//! CC BY 4.0, "clear and visible attribution with a link to haveibeenpwned.com" wherever
//! it is shown, which each breach's own page there is. Only breaches it has verified,
//! and that were of the website's own accounts: not lists put together from elsewhere,
//! nor what malware took from people's devices. No breach on the list means none it
//! knows of, and nothing is said.
//!
//! [Read from haveibeenpwned.com on 2026-12-29: 1,067 breaches.]

use super::lists::{one_by_one, List};
use super::{service, Credit, Matched, CC_BY_4};
use crate::error::Result;
use crate::http::Http;
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const API: &str = "https://haveibeenpwned.com/api/v3/breaches";
static LIST: List = List::new("breaches", API);

/// The leaks known of the service's website.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Breaches {
    /// The newest first; never empty.
    pub found: Vec<Breach>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Breach {
    /// The website it was of: `adobe.com`.
    pub site: String,
    /// When it happened, as well as is known: `2013-10-04`.
    pub date: String,
    pub accounts: u64,
    /// What leaked of each, in Have I Been Pwned's words ("Email addresses").
    pub kinds: Vec<String>,
    /// Its page at Have I Been Pwned.
    pub credit: Credit,
}

/// A breach as it is kept: what is read of the list.
#[derive(Serialize, Deserialize)]
struct Kept {
    name: String,
    site: String,
    date: String,
    accounts: u64,
    kinds: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Said {
    name: String,
    #[serde(default)]
    domain: String,
    #[serde(default)]
    breach_date: String,
    #[serde(default)]
    pwn_count: u64,
    #[serde(default)]
    data_classes: Vec<String>,
    #[serde(default)]
    is_verified: bool,
    #[serde(default)]
    is_fabricated: bool,
    #[serde(default)]
    is_retired: bool,
    #[serde(default)]
    is_spam_list: bool,
    #[serde(default)]
    is_malware: bool,
    #[serde(default)]
    is_stealer_log: bool,
}

fn read(text: &str) -> Option<Vec<Kept>> {
    let all: Vec<Said> = one_by_one(serde_json::from_str(text).ok()?)?;
    let kept: Vec<Kept> = all
        .into_iter()
        .filter(|one| one.is_verified && !one.domain.is_empty())
        .filter(|one| {
            !(one.is_fabricated || one.is_retired || one.is_spam_list || one.is_malware || one.is_stealer_log)
        })
        // (Its page's address is made of the name.)
        .filter(|one| one.name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')))
        .map(|one| Kept {
            name: one.name,
            site: one.domain.to_ascii_lowercase(),
            date: one.breach_date,
            accounts: one.pwn_count,
            kinds: one.data_classes,
        })
        .collect();
    (!kept.is_empty()).then_some(kept)
}

/// The breaches of this website, or of the site it is a part of.
pub fn fetch(http: &dyn Http, dir: &Path, now: u64, site: &(String, Matched)) -> Result<Option<Breaches>> {
    let (host, matched) = site;
    let list = LIST.get(http, dir, now, read)?;
    let sites = service::climb(host);
    let mut found: Vec<Breach> = list
        .into_iter()
        .filter(|one| sites.contains(&one.site.as_str()))
        .map(|one| Breach {
            credit: Credit::new(
                "Have I Been Pwned", // (not shown)
                format!("https://haveibeenpwned.com/Breach/{}", one.name),
                CC_BY_4,
                *matched,
            ),
            site: one.site,
            date: one.date,
            accounts: one.accounts,
            kinds: one.kinds,
        })
        .collect();
    found.sort_by(|a, b| b.date.cmp(&a.date));
    Ok((!found.is_empty()).then_some(Breaches { found }))
}
