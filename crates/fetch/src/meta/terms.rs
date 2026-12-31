//! What a service's terms ask of the people who use it, as graded by the volunteers of
//! ToS;DR ("Terms of Service; Didn't Read").
//!
//! * `GET https://api.tosdr.org/search/v5?query={site}`: the services with that website,
//!   each with its grade, `A` (best) to `E`, or `N/A`.
//! * `GET https://api.tosdr.org/service/v3?id={id}`: the points the grade is made of,
//!   each good, neutral, bad or a blocker.
//!
//! No key; 1,000 requests an hour. CC BY-SA 3.0. There is no whole list without a key,
//! so the website is asked about, once a week and only for an app that has one. Grades
//! can be years old, so the date always goes with one.
//!
//! [Run against api.tosdr.org on 2026-12-29 for Spotify: grade E.]

use super::{service, Credit, Matched, CC_BY_SA_3};
use crate::error::{Error, Result};
use crate::http::Http;
use serde::{Deserialize, Serialize};

pub const API: &str = "https://api.tosdr.org";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Terms {
    /// The service as ToS;DR names it, and the website it was found by.
    pub name: String,
    pub site: String,
    /// `A` to `E`.
    pub grade: char,
    /// When ToS;DR last changed its entry: `2026-06-17`.
    pub date: String,
    /// How many of the points speak for it, and against it.
    pub good: usize,
    pub bad: usize,
    /// The worst of them, in ToS;DR's words, which are English: three at most.
    pub worst: Vec<String>,
    pub credit: Credit,
}

#[derive(Deserialize)]
struct Search {
    #[serde(default)]
    services: Vec<Service>,
}

#[derive(Deserialize)]
struct Service {
    id: u64,
    #[serde(default)]
    name: String,
    #[serde(default)]
    urls: Vec<String>,
    #[serde(default)]
    rating: Option<String>,
    #[serde(default)]
    updated_at: String,
}

#[derive(Deserialize)]
struct Points {
    #[serde(default)]
    points: Vec<Point>,
}

#[derive(Deserialize)]
struct Point {
    #[serde(default)]
    status: String,
    #[serde(default)]
    case: Option<Case>,
}

#[derive(Deserialize)]
struct Case {
    #[serde(default)]
    title: String,
    #[serde(default)]
    classification: String,
    #[serde(default)]
    weight: i64,
}

/// The grade of the service at this website, or `None` where ToS;DR has given none.
pub fn fetch(http: &dyn Http, site: &(String, Matched)) -> Result<Option<Terms>> {
    let (host, matched) = site;
    let whole = service::whole_site(host);
    let text = match super::get(http, &format!("{API}/search/v5?query={whole}")) {
        Ok(text) => text,
        Err(Error::NotFound(_)) => return Ok(None),
        Err(e) => return Err(e),
    };
    let search: Search = serde_json::from_str(&text)?;
    // The nearest first: `music.youtube.com` before `youtube.com`. A search also gives
    // services that only have the word in their name.
    let service = service::climb(host).into_iter().find_map(|at| {
        let found = search.services.iter().find(|service| {
            service.urls.iter().any(|url| {
                let url = url.trim().to_ascii_lowercase();
                url.strip_prefix("www.").unwrap_or(&url) == at
            }) && grade_of(service).is_some()
        });
        found.map(|service| (at, service))
    });
    let Some((at, service, grade)) = service.and_then(|(at, service)| Some((at, service, grade_of(service)?))) else {
        return Ok(None);
    };
    let said: Points = serde_json::from_str(&super::get(http, &format!("{API}/service/v3?id={}", service.id))?)?;
    let mut cases: Vec<Case> =
        said.points.into_iter().filter(|point| point.status == "approved").filter_map(|point| point.case).collect();
    let count = |kinds: &[&str]| cases.iter().filter(|case| kinds.contains(&case.classification.as_str())).count();
    let (good, bad) = (count(&["good"]), count(&["bad", "blocker"]));
    cases.retain(|case| ["bad", "blocker"].contains(&case.classification.as_str()) && !case.title.trim().is_empty());
    cases.sort_by_key(|case| (case.classification != "blocker", -case.weight));
    let mut worst: Vec<String> = Vec::new();
    for case in cases {
        let title = case.title.trim().to_string();
        if worst.len() < 3 && !worst.contains(&title) {
            worst.push(title);
        }
    }
    Ok(Some(Terms {
        name: service.name.clone(),
        site: at.to_string(),
        grade,
        date: service.updated_at.chars().take(10).collect(),
        good,
        bad,
        worst,
        credit: Credit::new("ToS;DR", format!("https://tosdr.org/en/service/{}", service.id), CC_BY_SA_3, *matched),
    }))
}

fn grade_of(service: &Service) -> Option<char> {
    let said = service.rating.as_deref()?.trim();
    let mut letters = said.chars();
    letters.next().filter(|grade| ('A'..='E').contains(grade) && letters.next().is_none())
}
