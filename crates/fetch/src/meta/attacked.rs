//! Whether attackers are known to have used a flaw in an app, from the list CISA (the
//! United States' agency for the safety of its networks) keeps of flaws that are.
//!
//! * `GET https://www.cisa.gov/sites/default/files/feeds/known_exploited_vulnerabilities.json`:
//!   every such flaw, by its CVE number, with whose product it is in and the day it was
//!   added. Fetched whole and searched here (see `super::lists`). CC0.
//!
//! Two things are read from it. A flaw known to be in the version on offer (see
//! [`super::security`]) that is on the list is one people are being attacked through. And
//! a flaw on the list in a product of this name by this maker says that the app is a
//! target; the list does not say which versions have it, so nor does this.
//!
//! [Read from cisa.gov on 2026-12-29: 1,870 flaws.]

use super::lists::{one_by_one, List};
use super::{Credit, Known, Matched, CC0};
use crate::error::Result;
use crate::http::Http;
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const API: &str = "https://www.cisa.gov/sites/default/files/feeds/known_exploited_vulnerabilities.json";
static LIST: List = List::new("attacked", API);

/// How long ago a flaw in an app of this name may have been added and still be told.
const LATELY: i64 = 2 * 365;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attacked {
    /// The flaws known in the version on offer that attackers use, the newest first.
    pub here: Vec<Flaw>,
    /// The newest one in any version of the app, where it was added within two years.
    /// (Left out where `here` has some.)
    pub before: Option<Flaw>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Flaw {
    /// `CVE-2025-8088`.
    pub id: String,
    /// The day CISA put it on the list.
    pub since: String,
    /// Used to take people's files hostage.
    pub ransom: bool,
    pub credit: Credit,
}

#[derive(Clone, Serialize, Deserialize)]
struct Said {
    #[serde(rename = "cveID")]
    id: String,
    #[serde(rename = "vendorProject", default)]
    maker: String,
    #[serde(default)]
    product: String,
    #[serde(rename = "dateAdded", default)]
    since: String,
    #[serde(rename = "knownRansomwareCampaignUse", default)]
    ransom: String,
}

fn read(text: &str) -> Option<Vec<Said>> {
    #[derive(Deserialize)]
    struct Whole {
        vulnerabilities: Vec<serde_json::Value>,
    }
    let mut all: Vec<Said> = one_by_one(serde_json::from_str::<Whole>(text).ok()?.vulnerabilities)?;
    // (The id becomes part of an address.)
    all.retain(|said| said.id.starts_with("CVE-") && said.id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'));
    all.sort_by(|a, b| b.since.cmp(&a.since));
    (!all.is_empty()).then_some(all)
}

/// The names the app's maker may be on the list by: those its sources give, and the name
/// of its website.
fn makers(known: &Known) -> Vec<String> {
    let site = known.website.as_deref().and_then(super::service::own_host);
    let site = site.as_deref().map(|host| super::service::whole_site(host).split('.').next().unwrap_or(host));
    let mut all = makers_named(known);
    all.extend(site.map(super::plain_name).filter(|name| name.chars().count() > 2));
    all.sort();
    all.dedup();
    all
}

/// The names its sources give the app's maker: as one writes it, the first part of its
/// winget id, and whose code it is.
pub(super) fn makers_named(known: &Known) -> Vec<String> {
    let winget = known.winget.as_deref().and_then(|id| id.split('.').next());
    let owner = known.repository.as_deref().and_then(|url| url.split('/').nth(3));
    std::iter::once(known.developer.as_str())
        .chain(winget)
        .chain(owner)
        .map(super::plain_name)
        .filter(|name| name.chars().count() > 2)
        .collect()
}

/// Is this flaw in a product of the app's name, by its maker? "Mozilla" makes it, and
/// "Mozilla Corporation" too. A product may be several: "Firefox and Thunderbird".
fn is_of(said: &Said, name: &str, makers: &[String]) -> bool {
    let maker = super::plain_name(&said.maker);
    let makes = |one: &String| {
        one == &maker || (maker.len() > 3 && one.starts_with(&maker)) || (one.len() > 3 && maker.starts_with(one))
    };
    let product = said.product.replace(" and ", ",");
    !name.is_empty()
        && product.split(',').map(super::plain_name).any(|one| one == name || format!("{maker}{one}") == name)
        && makers.iter().any(makes)
}

/// `cves` are the ids of the flaws known in the version on offer.
pub fn fetch(http: &dyn Http, dir: &Path, now: u64, known: &Known, cves: &[String]) -> Result<Option<Attacked>> {
    let list = LIST.get(http, dir, now, read)?;
    let flaw = |said: &Said, matched: Matched| Flaw {
        id: said.id.clone(),
        since: said.since.clone(),
        ransom: said.ransom.eq_ignore_ascii_case("known"),
        credit: Credit::new(
            "CISA", // (not shown)
            format!("https://www.cisa.gov/known-exploited-vulnerabilities-catalog?search_api_fulltext={}", said.id),
            CC0,
            matched,
        ),
    };
    let here: Vec<Flaw> =
        list.iter().filter(|said| cves.contains(&said.id)).map(|said| flaw(said, Matched::Itself)).collect();
    let (name, makers) = (super::plain_name(&known.name), makers(known));
    let lately = |said: &&Said| crate::model::days_since(&said.since, now).is_some_and(|days| days < LATELY);
    // (Flaws of long ago are still being added: one of 2009 is not of an app of today.)
    let year = |text: &str| text.get(..4).and_then(|year| year.parse::<i32>().ok());
    let recent = |said: &&Said| {
        let found = said.id.strip_prefix("CVE-").and_then(year);
        found.zip(year(&said.since)).is_some_and(|(found, since)| since - found <= 2)
    };
    let before = match here.is_empty() {
        true => list.iter().filter(lately).filter(recent).find(|said| is_of(said, &name, &makers)),
        false => None,
    };
    let before = before.map(|said| flaw(said, Matched::NameAndDeveloper));
    Ok((!here.is_empty() || before.is_some()).then_some(Attacked { here, before }))
}

/// What it is asked with, as words to compare with last time's.
pub(super) fn inputs(known: &Known, security: Option<&super::security::Security>) -> String {
    format!("{}|{}|{}", known.name, makers(known).join(","), cves(known, security).join(","))
}

/// The CVE ids of the flaws known in the version on offer. (None where what is known is of
/// another version: the last one's, while the places asked about this one do not answer.)
pub(super) fn cves(known: &Known, security: Option<&super::security::Security>) -> Vec<String> {
    let mut all: Vec<String> = security
        .filter(|security| security.version == known.version.trim())
        .into_iter()
        .flat_map(|security| &security.advisories)
        .flat_map(|advisory| std::iter::once(&advisory.id).chain(&advisory.aliases))
        .filter(|id| id.starts_with("CVE-"))
        .cloned()
        .collect();
    all.sort();
    all.dedup();
    all
}
