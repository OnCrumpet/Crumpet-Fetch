//! Lists that are fetched whole and searched on the device: the breaches Have I Been
//! Pwned knows of, the flaws CISA says are used in attacks, which websites have
//! two-step sign-in, how an account is deleted. Asking such a place about one app at
//! a time would tell it which apps a person looks at; its whole list tells it nothing.
//!
//! Each is asked for at most once a day, cut down to what is read, and kept in
//! `lists/` beside what is kept of each app. Where a place cannot be reached, the list
//! kept before goes on being used, and the place is left alone for an hour.

use crate::error::{Error, Result};
use crate::http::Http;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Mutex;

/// How long a list is used before it is asked for again.
const FRESH: u64 = super::DAY;

/// One such list: the name it is kept under, where it is, and what keeps two app
/// pages opened at once from both fetching it.
pub(super) struct List {
    name: &'static str,
    url: &'static str,
    turn: Mutex<()>,
}

/// What is kept of one: when it came, when it was last asked for, and what was read.
#[derive(Serialize, Deserialize)]
struct Kept<T> {
    came: u64,
    asked: u64,
    held: Option<T>,
}

/// One entry of a list, where it can be read.
pub(super) fn read_one<T: DeserializeOwned>(one: serde_json::Value) -> Option<T> {
    serde_json::from_value(one).ok()
}

/// The entries of a list, each read by itself: one that is broken, or of a kind not known
/// here, does not lose the rest. `None` where most of them are: the list has changed its
/// shape, and the one kept before is better.
pub(super) fn one_by_one<T: DeserializeOwned>(all: Vec<serde_json::Value>) -> Option<Vec<T>> {
    let whole = all.len();
    let read: Vec<T> = all.into_iter().filter_map(read_one).collect();
    (read.len() * 2 >= whole).then_some(read)
}

impl List {
    pub(super) const fn new(name: &'static str, url: &'static str) -> List {
        List { name, url, turn: Mutex::new(()) }
    }

    /// The list as `read` makes it out of the place's answer: the one kept, or a new
    /// one where that is a day old. An answer `read` finds nothing in is not a list
    /// (a page that says "try later"), and never takes the place of one.
    pub(super) fn get<T: Serialize + DeserializeOwned>(
        &self,
        http: &dyn Http,
        dir: &Path,
        now: u64,
        read: impl FnOnce(&str) -> Option<T>,
    ) -> Result<T> {
        let _turn = self.turn.lock().unwrap_or_else(|e| e.into_inner());
        let file = dir.join("lists").join(format!("{}.json", self.name));
        let mut kept: Kept<T> = std::fs::read(&file)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or(Kept { came: 0, asked: 0, held: None });
        // (A clock set back does not make a list fresh for years.)
        let since = |then: u64| if then > now { u64::MAX } else { now - then };
        let fresh = kept.held.is_some() && since(kept.came) < FRESH;
        let waits = kept.asked != 0 && since(kept.asked) < super::AFTER_FAILING;
        if !fresh && !waits {
            // (`get_private` keeps no copy of its own: megabytes, cut down here.)
            let answer = match super::waiting(http, self.url) {
                true => Err(Error::RateLimited { source: "a metadata source", hint: String::new() }), // (not shown)
                false => http.get_private(self.url),
            };
            if let Some(held) = answer.ok().and_then(|text| read(&text)) {
                kept = Kept { came: now, asked: 0, held: Some(held) };
            } else {
                kept.asked = now;
            }
            super::write_whole(&file, &kept);
        }
        let none = || Error::Network(format!("no list from {}", self.url)); // (not shown)
        kept.held.ok_or_else(none)
        // (not shown)
    }
}
