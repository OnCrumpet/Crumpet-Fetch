//! endoflife.date: until when the version on offer gets fixes, for the runtimes and
//! big apps it lists. A fact about safety: a version past its end gets no more
//! security fixes.
//!
//! * `GET https://endoflife.date/api/v1/identifiers/repology` and `…/identifiers/purl`:
//!   which product each Repology project and each package address (`pkg:github/…`) is.
//! * `GET https://endoflife.date/api/v1/products/{name}`: its release cycles, each with
//!   its end of support.
//!
//! A product is matched only by one of those ids, never by name: a name alone would
//! tie "Firefox" the app to "Firefox ESR". The version on offer must then fall in one
//! of its cycles (`162.0.1` in `162`), or nothing is said. endoflife.date is MIT.
//!
//! [Run against endoflife.date on 2026-12-13 for Firefox.]

use super::{Credit, Ids, Known, Licence, Matched};
use crate::error::{Error, Result};
use crate::http::{url_encode, Http};
use serde::{Deserialize, Serialize};

pub const API: &str = "https://endoflife.date/api/v1";
const MIT: Licence =
    Licence { name: "MIT", link: "https://github.com/endoflife-date/endoflife.date/blob/master/LICENSE" }; // (not shown)

/// How long the version on offer is supported.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Support {
    /// The product as endoflife.date names it ("Firefox").
    pub product: String,
    /// The release cycle the version is in ("162").
    pub cycle: String,
    /// Past its end of support: no more fixes.
    pub ended: bool,
    /// When support ends or ended (`2027-01-12`); empty where no date is set.
    pub ends: String,
    /// The newest release in the same cycle ("162.0.1").
    pub latest_in_cycle: String,
    /// The newest cycle there is, for saying what to move to.
    pub newest_cycle: String,
    pub credit: Credit,
}

#[derive(Deserialize)]
struct Listed {
    #[serde(default)]
    result: Vec<Identifier>,
}

#[derive(Deserialize)]
struct Identifier {
    identifier: String,
    product: ProductRef,
}

#[derive(Deserialize)]
struct ProductRef {
    name: String,
}

#[derive(Deserialize)]
struct Product {
    result: ProductResult,
}

#[derive(Deserialize)]
struct ProductResult {
    name: String,
    #[serde(default)]
    label: String,
    #[serde(default)]
    releases: Vec<Cycle>,
    #[serde(default)]
    links: Option<Links>,
}

#[derive(Deserialize)]
struct Links {
    html: Option<String>,
}

#[derive(Deserialize)]
struct Cycle {
    name: String,
    #[serde(rename = "isEol", default)]
    is_eol: bool,
    #[serde(rename = "eolFrom", default)]
    eol_from: Option<String>,
    #[serde(default)]
    latest: Option<Latest>,
}

#[derive(Deserialize)]
struct Latest {
    name: String,
}

/// The support of the version on offer, where endoflife.date lists the product.
/// `ask_repology`: whether Repology may be asked which of its projects the app is.
/// (Wikidata's word on that is taken either way.)
pub fn support(http: &dyn Http, known: &Known, ids: &Ids, ask_repology: bool) -> Result<Option<Support>> {
    let version = known.version.trim().trim_start_matches(['v', 'V']);
    if version.is_empty() {
        return Ok(None);
    }
    let mut product = None;
    let project = match &ids.repology {
        None if ask_repology => super::repology::project(http, known, ids)?,
        named => named.clone(),
    };
    if let Some((name, matched)) = project {
        let listed: Listed = serde_json::from_str(&super::get(http, &format!("{API}/identifiers/repology"))?)?;
        product = listed.result.into_iter().find(|id| id.identifier == name).map(|id| (id.product.name, matched));
    }
    if product.is_none() {
        if let Some((code, matched)) = &ids.repository {
            if let Some(project) = code.strip_prefix("https://github.com/") {
                let purl = format!("pkg:github/{}", project.to_lowercase());
                let listed: Listed = serde_json::from_str(&super::get(http, &format!("{API}/identifiers/purl"))?)?;
                product = listed
                    .result
                    .into_iter()
                    .find(|id| id.identifier.to_lowercase() == purl)
                    .map(|id| (id.product.name, *matched));
            }
        }
    }
    let Some((name, matched)) = product else { return Ok(None) };
    let text = match super::get(http, &format!("{API}/products/{}", url_encode(&name))) {
        Ok(text) => text,
        Err(Error::NotFound(_)) => return Ok(None),
        Err(e) => return Err(e),
    };
    Ok(read(&text, version, matched))
}

/// The cycle `version` is in, from a product's answer: the longest cycle name it
/// starts with, as a whole part (`162` takes `162.0.1`, not `1620.1`).
pub fn read(text: &str, version: &str, matched: Matched) -> Option<Support> {
    let product: Product = serde_json::from_str(text).ok()?;
    let product = product.result;
    let cycle = product
        .releases
        .iter()
        .filter(|cycle| {
            !cycle.name.is_empty()
                && (version == cycle.name
                    || version.strip_prefix(&cycle.name).is_some_and(|rest| rest.starts_with(['.', '-', '+', ' '])))
        })
        .max_by_key(|cycle| cycle.name.len())?;
    let link = product
        .links
        .and_then(|links| links.html)
        .filter(|link| link.starts_with("https://endoflife.date/"))
        .unwrap_or_else(|| format!("https://endoflife.date/{}", product.name));
    Some(Support {
        product: if product.label.is_empty() { product.name.clone() } else { product.label.clone() },
        cycle: cycle.name.clone(),
        ended: cycle.is_eol,
        ends: cycle.eol_from.clone().unwrap_or_default(),
        latest_in_cycle: cycle.latest.as_ref().map(|latest| latest.name.clone()).unwrap_or_default(),
        newest_cycle: product.releases.first().map(|newest| newest.name.clone()).unwrap_or_default(),
        credit: Credit::new("endoflife.date", link, MIT, matched),
    })
}
