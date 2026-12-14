//! F-Droid's anti-features: what an app on F-Droid does that its makers might rather
//! not say (advertising, tracking, depending on a service that is not free).
//!
//! * `GET https://gitlab.com/fdroid/fdroiddata/-/raw/master/metadata/{id}.yml`: the
//!   app's own entry in F-Droid's data, which F-Droid's list of its interfaces names
//!   for this. Its interface for packages (`/api/v1/packages/`) does not carry them,
//!   and its whole index is some 80 MB.
//!
//! The entry's `AntiFeatures` apply to every version; a build's own `antifeatures`
//! to that build, of which the newest is read. F-Droid's data is AGPL-3.0.
//!
//! [Run against gitlab.com on 2026-12-13 for NewPipe (NonFreeNet).]

use super::{Credit, Ids, Licence};
use crate::error::{Error, Result};
use crate::http::Http;
use serde::{Deserialize, Serialize};

pub const DATA: &str = "https://gitlab.com/fdroid/fdroiddata/-/raw/master/metadata";
const AGPL_3: Licence = Licence { name: "AGPL-3.0", link: "https://www.gnu.org/licenses/agpl-3.0.html" }; // (not shown)

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AntiFeatures {
    /// None at all is said as an empty list: F-Droid has the app and found none.
    pub found: Vec<AntiFeature>,
    pub credit: Credit,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AntiFeature {
    /// F-Droid's id for it: `NonFreeNet`.
    pub id: String,
    /// What it means, in F-Droid's words.
    pub meaning: String,
    /// What the app's entry says of it in particular, in English where F-Droid has it.
    pub detail: String,
}

/// F-Droid's anti-features and what each means (f-droid.org/docs/Anti-Features).
pub const MEANINGS: [(&str, &str); 10] = [
    ("Ads", "Shows advertising"),
    ("DisabledAlgorithm", "Signed using an unsafe algorithm"),
    ("KnownVuln", "Has a known security vulnerability"),
    ("NonFreeAdd", "Promotes other apps or add-ons that are not free"),
    ("NonFreeAssets", "Has pictures, sounds or other media that are not free"),
    ("NonFreeDep", "Needs another app that is not free"),
    ("NonFreeNet", "Promotes or depends on a network service that is not free"),
    ("NoSourceSince", "Its source code is no longer available"),
    ("TetheredNet", "Depends on one particular server of a network service"),
    ("Tracking", "Tracks or reports your activity, even if that can be turned off"),
];

/// The app's anti-features, or `None` for an app F-Droid's own repository does not
/// have.
pub fn fetch(http: &dyn Http, ids: &Ids) -> Result<Option<AntiFeatures>> {
    let Some((id, matched)) = &ids.fdroid else { return Ok(None) };
    if !crate::model::valid_key(crate::model::SourceKind::FDroid, id) {
        return Ok(None);
    }
    let text = match super::get(http, &format!("{DATA}/{id}.yml")) {
        Ok(text) => text,
        Err(Error::NotFound(_)) => return Ok(None),
        Err(e) => return Err(e),
    };
    let found = read(&text);
    Ok(Some(AntiFeatures {
        found,
        credit: Credit::new("F-Droid", format!("https://f-droid.org/packages/{id}/"), AGPL_3, *matched),
    }))
}

/// The anti-features an entry names: the entry's own, and those of its newest build.
/// (Its YAML is read line by line: the two keys are always written the same way by
/// F-Droid's tools, as a list of ids or a map of ids to reasons by language.)
pub fn read(yaml: &str) -> Vec<AntiFeature> {
    let lines: Vec<&str> = yaml.lines().collect();
    let mut found: Vec<AntiFeature> = Vec::new();
    let mut add = |id: &str, detail: &str| {
        let id = id.trim().trim_matches(['\'', '"', ':']).to_string();
        if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric()) {
            return;
        }
        match found.iter_mut().find(|known| known.id == id) {
            Some(known) if known.detail.is_empty() => known.detail = detail.to_string(),
            Some(_) => {}
            None => {
                let meaning = MEANINGS.iter().find(|(known, _)| *known == id).map(|(_, meaning)| meaning.to_string());
                found.push(AntiFeature { meaning: meaning.unwrap_or_default(), detail: detail.to_string(), id });
            }
        }
    };
    // Where each block starts: the entry's, and the newest build's.
    let top = lines.iter().position(|line| line.starts_with("AntiFeatures:"));
    let builds = lines.iter().position(|line| line.starts_with("Builds:"));
    let newest_build = builds.and_then(|start| {
        let end = lines
            .iter()
            .skip(start + 1)
            .position(|line| !line.is_empty() && !line.starts_with(' '))
            .map_or(lines.len(), |at| start + 1 + at);
        let last = (start..end).rev().find(|at| lines[*at].trim_start().starts_with("- versionName:"))?;
        (last..end).find(|at| lines[*at].trim_start().starts_with("antifeatures:")).filter(|at| {
            // Not the next build's.
            !(last + 1..*at).any(|between| lines[between].trim_start().starts_with("- versionName:"))
        })
    });
    for start in top.into_iter().chain(newest_build) {
        let line = lines[start];
        let indent = line.len() - line.trim_start().len();
        // Written on one line: `AntiFeatures: [Ads, Tracking]`.
        if let Some(inline) = line.split_once(':').map(|(_, rest)| rest.trim()).filter(|rest| rest.starts_with('[')) {
            for id in inline.trim_matches(['[', ']']).split(',') {
                add(id, "");
            }
            continue;
        }
        let mut at = start + 1;
        while at < lines.len() {
            let line = lines[at];
            let depth = line.len() - line.trim_start().len();
            if !line.trim().is_empty() && (depth <= indent && !line.trim_start().starts_with("- ") || depth < indent) {
                break;
            }
            let trimmed = line.trim();
            if let Some(id) = trimmed.strip_prefix("- ") {
                if depth <= indent + 2 && !id.contains(':') {
                    add(id, "");
                } else if depth <= indent + 2 {
                    break;
                }
            } else if trimmed.ends_with(':') && depth == indent + 2 {
                // `NonFreeNet:` and its reasons, by language, below it.
                let reason = lines
                    .iter()
                    .skip(at + 1)
                    .take_while(|next| next.len() - next.trim_start().len() > depth)
                    .find_map(|next| next.trim().strip_prefix("en-US:"))
                    .unwrap_or("")
                    .trim()
                    .trim_matches(['\'', '"']);
                add(trimmed, reason);
            } else if depth == indent + 2 && trimmed.contains(':') {
                // `Ads: {}` and the like.
                add(trimmed.split(':').next().unwrap_or(""), "");
            }
            at += 1;
        }
    }
    found
}
