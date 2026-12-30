//! How many times people opened an app's Wikipedia article in the last whole month: a
//! measure of how well known it is that no store has made, the same for a free program
//! and a sold one.
//!
//! * `GET https://wikimedia.org/api/rest_v1/metrics/pageviews/per-article/{project}/all-access/user/{title}/monthly/{from}/{to}`:
//!   the views of each month, robots left out. 404 where it has none. The month that is
//!   still running is counted as far as it has come, so it is never asked for.
//!
//! The English article is counted where there is one, whatever language the person reads,
//! so that two apps can be compared; else the one in the person's language. Wikimedia
//! gives these numbers away (CC0): <https://doc.wikimedia.org/generated-data-platform/aqs/analytics-api/>.
//!
//! [Run against wikimedia.org on 2026-12-29 for Hades: 23,465 in October, 22,992 in
//! November.]

use super::wikidata::{language_code, Identity};
use super::{Credit, Matched, CC0};
use crate::error::{Error, Result};
use crate::http::{url_encode, Http};
use serde::{Deserialize, Serialize};

const API: &str = "https://wikimedia.org/api/rest_v1/metrics/pageviews/per-article";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Views {
    pub views: u64,
    /// The month they were counted in: `2026-11`.
    pub month: String,
    /// The language of the article (`en`).
    pub language: String,
    pub credit: Credit,
}

#[derive(Deserialize)]
struct Answer {
    items: Vec<Month>,
}

#[derive(Deserialize)]
struct Month {
    /// `2026110100`
    timestamp: String,
    views: u64,
}

/// The article that is counted: its language and title.
pub fn article(identity: &Identity, language: &str) -> Option<(String, String)> {
    let own = language_code(language);
    let found = ["en", own.as_str()].into_iter().find_map(|code| Some((code, identity.wikipedia.get(code)?)));
    found.map(|(code, title)| (code.to_string(), title.clone()))
}

/// The two months before the one this moment is in, the later one last: `(2026, 11)`.
/// (On a month's first day the one before may not be counted yet.)
fn months(now: u64) -> [(u32, u32); 2] {
    let today = crate::model::date_from_unix(now as i64);
    let number = |part: Option<&str>| part.and_then(|part| part.parse::<u32>().ok()).unwrap_or(1);
    let mut parts = today.split('-');
    let this = (number(parts.next()), number(parts.next()));
    let before = |(year, month): (u32, u32)| if month <= 1 { (year.saturating_sub(1), 12) } else { (year, month - 1) };
    [before(before(this)), before(this)]
}

/// The last month that can have been counted, as words: another one is asked for anew.
pub fn last_month(now: u64) -> String {
    let [_, (year, month)] = months(now);
    format!("{year}-{month:02}")
}

pub fn fetch(http: &dyn Http, identity: &Identity, language: &str, now: u64) -> Result<Option<Views>> {
    let Some((code, title)) = article(identity, language) else { return Ok(None) };
    let title = url_encode(&title.replace(' ', "_"));
    let [(year, month), (end_year, end_month)] = months(now);
    // (Whole months: from the first day of the one to a day the other is sure to have.)
    let url = format!(
        "{API}/{code}.wikipedia/all-access/user/{title}/monthly/{year}{month:02}0100/{end_year}{end_month:02}2800"
    );
    let text = match super::get(http, &url) {
        Ok(text) => text,
        Err(Error::NotFound(_)) => return Ok(None),
        Err(e) => return Err(e),
    };
    let answer: Answer = serde_json::from_str(&text)?;
    let last = last_month(now).replace('-', "");
    let counted = answer.items.into_iter().filter(|one| one.timestamp.len() >= 6 && one.timestamp.is_ascii());
    let newest = counted.filter(|one| one.timestamp[..6] <= *last).max_by(|a, b| a.timestamp.cmp(&b.timestamp));
    Ok(newest.map(|newest| Views {
        views: newest.views,
        month: format!("{}-{}", &newest.timestamp[..4], &newest.timestamp[4..6]),
        language: code.clone(),
        credit: Credit::new(
            "Wikimedia Pageviews", // (not shown)
            format!("https://pageviews.wmcloud.org/?project={code}.wikipedia.org&pages={title}"),
            CC0,
            Matched::Wikidata,
        ),
    }))
}
