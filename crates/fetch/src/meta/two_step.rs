//! Whether an account at a service can be protected with a second step, from 2FA
//! Directory.
//!
//! * `GET https://api.2fa.directory/v4/all.json`: every website it lists, with the kinds
//!   of second step each has; an empty entry for one it lists as having none. No key.
//!   Fetched whole and searched here (see `super::lists`).
//!
//! MIT, with credit. (It asks a commercial user to consider sponsoring it.) A website
//! it does not list is one it knows nothing of, and nothing is said.
//!
//! [Read from api.2fa.directory on 2026-12-29.]

use super::lists::{read_one, List};
use super::{service, Credit, Matched, MIT};
use crate::error::Result;
use crate::http::Http;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

pub const API: &str = "https://api.2fa.directory/v4/all.json";
static LIST: List = List::new("two-step", API);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TwoStep {
    /// The website it is of.
    pub site: String,
    /// `totp` (a code from an app), `u2f` (a security key), `sms`, `call`, `email`,
    /// `custom-software`, `custom-hardware`. Empty where it has none.
    pub methods: Vec<String>,
    /// The service's own page on how to turn it on, where one is given.
    pub how: String,
    pub credit: Credit,
}

#[derive(Default, Serialize, Deserialize)]
struct Said {
    #[serde(default)]
    methods: Vec<String>,
    #[serde(default)]
    documentation: String,
}

fn read(text: &str) -> Option<BTreeMap<String, Said>> {
    let all: BTreeMap<String, serde_json::Value> = serde_json::from_str(text).ok()?;
    let whole = all.len();
    let read: BTreeMap<String, Said> = all.into_iter().filter_map(|(site, one)| Some((site, read_one(one)?))).collect();
    (!read.is_empty() && read.len() * 2 >= whole).then_some(read)
}

pub fn fetch(http: &dyn Http, dir: &Path, now: u64, site: &(String, Matched)) -> Result<Option<TwoStep>> {
    let (host, matched) = site;
    let mut list = LIST.get(http, dir, now, read)?;
    Ok(service::climb(host).into_iter().find_map(|at| {
        let said = list.remove(at)?;
        Some(TwoStep {
            site: at.to_string(),
            methods: said.methods,
            how: Some(said.documentation).filter(|url| url.starts_with("https://")).unwrap_or_default(),
            credit: Credit::new("2FA Directory", "https://2fa.directory/", MIT, *matched), // (not shown)
        })
    }))
}
