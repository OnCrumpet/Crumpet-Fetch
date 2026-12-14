//! OpenSSF Scorecard: how a GitHub project keeps its house, scored from its repository
//! once a week by the OpenSSF.
//!
//! * `GET https://api.scorecard.dev/projects/github.com/{owner}/{repo}`: an overall
//!   score out of ten and a score for each check. 404 for a project not scanned.
//!
//! Only the checks a person can make sense of are kept (see [`WANTED`]). The results are
//! CDLA-Permissive-2.0, whose text goes with them as a link.
//!
//! [Run against api.scorecard.dev on 2026-12-13 for Kodi (xbmc/xbmc, 6.4) and Heroic
//! Games Launcher (not scanned).]

use super::{Credit, Ids, CDLA_PERMISSIVE_2};
use crate::error::{Error, Result};
use crate::http::Http;
use serde::{Deserialize, Serialize};

pub const API: &str = "https://api.scorecard.dev/projects/github.com";

/// The checks kept, in the order shown: is it kept up, are changes looked at by a
/// second person, are its releases signed, could its automation be turned against it,
/// does it ship files that cannot be read, does it say how to report a problem.
pub const WANTED: [&str; 7] = [
    "Maintained",
    "Code-Review",
    "Signed-Releases",
    "Dangerous-Workflow",
    "Vulnerabilities",
    "Binary-Artifacts",
    "Security-Policy",
];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Scorecard {
    /// Out of ten.
    pub score: f32,
    /// When it was scanned: `2026-12-07`.
    pub date: String,
    pub checks: Vec<Check>,
    pub credit: Credit,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Check {
    /// Scorecard's name for it ("Code-Review").
    pub name: String,
    /// Out of ten; `None` where the check does not apply (a project with no releases
    /// has none to sign).
    pub score: Option<u8>,
    /// Scorecard's words for why ("Found 18/21 approved changesets").
    pub reason: String,
}

#[derive(Deserialize)]
struct Answer {
    score: f32,
    #[serde(default)]
    date: String,
    #[serde(default)]
    checks: Vec<Said>,
}

#[derive(Deserialize)]
struct Said {
    name: String,
    score: i32,
    #[serde(default)]
    reason: String,
}

/// The project's scorecard, or `None` where it is not on GitHub or was never scanned.
pub fn fetch(http: &dyn Http, ids: &Ids) -> Result<Option<Scorecard>> {
    let Some((code, matched)) = &ids.repository else { return Ok(None) };
    let Some(project) = code.strip_prefix("https://github.com/") else { return Ok(None) };
    let url = format!("{API}/{project}");
    let text = match super::get(http, &url) {
        Ok(text) => text,
        Err(Error::NotFound(_)) => return Ok(None),
        Err(e) => return Err(e),
    };
    Ok(read(&text, project, *matched))
}

/// Scorecard's answer, with the wanted checks.
pub fn read(text: &str, project: &str, matched: super::Matched) -> Option<Scorecard> {
    let answer: Answer = serde_json::from_str(text).ok()?;
    if !(0.0..=10.0).contains(&answer.score) {
        return None;
    }
    let checks = WANTED
        .iter()
        .filter_map(|wanted| answer.checks.iter().find(|check| check.name == *wanted))
        .map(|check| Check {
            name: check.name.clone(),
            score: u8::try_from(check.score).ok().filter(|score| *score <= 10),
            reason: check.reason.trim().to_string(),
        })
        .collect();
    Some(Scorecard {
        score: answer.score,
        date: answer.date.get(..10).unwrap_or(&answer.date).to_string(),
        checks,
        credit: Credit::new(
            "OpenSSF Scorecard",
            format!("https://scorecard.dev/viewer/?uri=github.com/{project}"),
            CDLA_PERMISSIVE_2,
            matched,
        ),
    })
}
