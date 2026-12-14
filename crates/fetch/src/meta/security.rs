//! Known vulnerabilities in the version on offer, from OSV.dev and GitHub's advisory
//! database. Facts about safety, and said as such: an advisory with its id, how bad it
//! is, the version that fixes it and a link to read it.
//!
//! * OSV.dev, `POST https://api.osv.dev/v1/query` with `{"package": {"name",
//!   "ecosystem"}, "version"}`: for a package in an ecosystem it covers (PyPI, npm,
//!   Debian:12, …), and for a project's code by its release's tag (ecosystem `GIT`,
//!   the name its address). No key, and no limit OSV.dev states.
//! * GitHub, `GET /repos/{owner}/{repo}/security-advisories`: the advisories a
//!   project published itself, which OSV.dev may not carry. Counted against GitHub's
//!   allowance like any other request.
//!
//! The tag is only asked for where the app comes from the project's own releases, whose
//! versions are its tags: a catalog's version ("21.3") is not the tag ("21.3-Omega"),
//! and OSV.dev says nothing at all of a tag it does not know, which would read as
//! "none known". Most of OSV.dev's data is CC BY 4.0, some CC BY-SA 4.0 (Ubuntu's,
//! Alpine's) or CC0 (RustSec's), credited by advisory. Chainguard's is for no
//! commercial use and is left out.
//!
//! [Run against api.osv.dev and api.github.com on 2026-12-13 for Heroic Games
//! Launcher (none known) and an old curl tag (many).]

use super::{Credit, Ids, Known, Licence, Matched, CC0, CC_BY_4, CC_BY_SA_4};
use crate::error::Result;
use crate::http::Http;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const OSV: &str = "https://api.osv.dev/v1/query";

/// What is known to be wrong with the version on offer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Security {
    /// The version looked up.
    pub version: String,
    /// What was asked about, for saying so: `GIT https://github.com/x/y at v1.2`,
    /// "PyPI jinja2 2.4.1". None found means none known of these, nothing more.
    pub asked: Vec<String>,
    pub advisories: Vec<Advisory>,
    pub credit: Credit,
}

/// One known vulnerability.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Advisory {
    /// `GHSA-…`, `CVE-…`, `PYSEC-…`.
    pub id: String,
    /// Its other ids (a GHSA's CVE).
    pub aliases: Vec<String>,
    pub summary: String,
    /// "critical", "high", "moderate", "low", as the advisory says; empty where it
    /// does not.
    pub severity: String,
    /// The first version that has it fixed, where one is named.
    pub fixed: String,
    pub credit: Credit,
}

/// The vulnerabilities known in the app's version, or `None` where there is nothing it
/// can be looked up by.
pub fn check(http: &dyn Http, known: &Known, ids: &Ids) -> Result<Option<Security>> {
    let mut asked = Vec::new();
    let mut advisories: Vec<Advisory> = Vec::new();
    let add = |found: Vec<Advisory>, advisories: &mut Vec<Advisory>| {
        for advisory in found {
            let seen = advisories.iter().any(|known| {
                known.id == advisory.id || known.aliases.contains(&advisory.id) || advisory.aliases.contains(&known.id)
            });
            if !seen {
                advisories.push(advisory);
            }
        }
    };
    let version = known.version.trim();
    // Its own releases' tags (see above).
    let own_releases = ["github:", "gitlab:", "codeberg:"].iter().any(|prefix| known.app.starts_with(prefix));
    let repository = ids.repository.as_ref().filter(|_| own_releases && !version.is_empty());
    if let Some((code, matched)) = repository {
        asked.push(format!("GIT {code} at {version}")); // (not shown)
        add(osv(http, "GIT", code, version, *matched)?, &mut advisories);
        if let Some(project) = known.github() {
            add(github(http, &project, version, *matched)?, &mut advisories);
        }
    }
    for (ecosystem, name, version) in &known.ecosystems {
        asked.push(format!("{ecosystem} {name} {version}"));
        add(osv(http, ecosystem, name, version, Matched::Package)?, &mut advisories);
    }
    if asked.is_empty() {
        return Ok(None);
    }
    Ok(Some(Security {
        version: version.to_string(),
        asked,
        advisories,
        credit: Credit::new("OSV.dev", "https://osv.dev/", CC_BY_4, Matched::Package),
    }))
}

/// OSV.dev's advisories for one package at one version.
fn osv(http: &dyn Http, ecosystem: &str, name: &str, version: &str, matched: Matched) -> Result<Vec<Advisory>> {
    let body = serde_json::json!({ "package": { "name": name, "ecosystem": ecosystem }, "version": version });
    if super::waiting(http, OSV) {
        return Err(crate::Error::RateLimited { source: "OSV.dev", hint: String::new() });
        // (not shown)
    }
    let answer: Value = serde_json::from_str(&http.post_json(OSV, &body.to_string())?)?;
    Ok(read_osv(&answer, matched))
}

/// The advisories in OSV.dev's answer (`{"vulns": [...]}`, or `{}` for none).
pub fn read_osv(answer: &Value, matched: Matched) -> Vec<Advisory> {
    let Some(vulns) = answer.get("vulns").and_then(Value::as_array) else { return Vec::new() };
    vulns
        .iter()
        .filter_map(|vuln| {
            let id = vuln.get("id")?.as_str()?.to_string();
            // Chainguard's advisories are licensed for no commercial use.
            if id.starts_with("CGA-") {
                return None;
            }
            let aliases = vuln
                .get("aliases")
                .and_then(Value::as_array)
                .map(|all| all.iter().filter_map(|alias| alias.as_str().map(str::to_string)).collect())
                .unwrap_or_default();
            let summary = vuln
                .get("summary")
                .and_then(Value::as_str)
                .or_else(|| vuln.get("details").and_then(Value::as_str).and_then(|details| details.lines().next()))
                .unwrap_or_default()
                .trim()
                .to_string();
            let severity = vuln
                .pointer("/database_specific/severity")
                .and_then(Value::as_str)
                .map(|said| said.to_lowercase())
                .filter(|said| ["critical", "high", "moderate", "medium", "low"].contains(&said.as_str()))
                .map(|said| if said == "medium" { "moderate".to_string() } else { said })
                .unwrap_or_default();
            // A fixed version, not a commit: from a range of versions.
            let fixed = vuln
                .get("affected")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .flat_map(|affected| affected.get("ranges").and_then(Value::as_array).into_iter().flatten())
                .filter(|range| range.get("type").and_then(Value::as_str) != Some("GIT"))
                .flat_map(|range| range.get("events").and_then(Value::as_array).into_iter().flatten())
                .find_map(|event| event.get("fixed")?.as_str().map(str::to_string))
                .unwrap_or_default();
            let link = format!("https://osv.dev/vulnerability/{id}");
            Some(Advisory {
                credit: Credit::new("OSV.dev", link, licence_of(&id), matched),
                id,
                aliases,
                summary,
                severity,
                fixed,
            })
        })
        .collect()
}

/// Whose terms an advisory is under, by the database its id comes from.
fn licence_of(id: &str) -> Licence {
    if id.starts_with("RUSTSEC-") || id.starts_with("HSEC-") {
        CC0
    } else if id.starts_with("USN-") || id.starts_with("UBUNTU-") || id.starts_with("ALPINE-") {
        CC_BY_SA_4
    } else {
        CC_BY_4
    }
}

/// The advisories a GitHub project published whose affected versions take in this one.
fn github(http: &dyn Http, project: &str, version: &str, matched: Matched) -> Result<Vec<Advisory>> {
    let url = format!("{}/repos/{project}/security-advisories?state=published&per_page=100", crate::http::github_api());
    let answer: Value = serde_json::from_str(&super::get(http, &url)?)?;
    Ok(read_github(&answer, version, matched))
}

/// The advisories in GitHub's answer that take in `version`.
pub fn read_github(answer: &Value, version: &str, matched: Matched) -> Vec<Advisory> {
    let Some(all) = answer.as_array() else { return Vec::new() };
    all.iter()
        .filter_map(|advisory| {
            let id = advisory.get("ghsa_id")?.as_str()?.to_string();
            let affecting: Vec<&Value> = advisory
                .get("vulnerabilities")
                .and_then(Value::as_array)?
                .iter()
                .filter(|vulnerability| {
                    vulnerability
                        .get("vulnerable_version_range")
                        .and_then(Value::as_str)
                        .is_some_and(|range| within(version, range))
                })
                .collect();
            let first = affecting.first()?;
            let link = advisory
                .get("html_url")
                .and_then(Value::as_str)
                .filter(|url| url.starts_with("https://github.com/"))
                .map_or_else(|| format!("https://github.com/advisories/{id}"), str::to_string);
            Some(Advisory {
                aliases: advisory
                    .get("cve_id")
                    .and_then(Value::as_str)
                    .map(|cve| vec![cve.to_string()])
                    .unwrap_or_default(),
                summary: advisory.get("summary").and_then(Value::as_str).unwrap_or_default().trim().to_string(),
                severity: advisory.get("severity").and_then(Value::as_str).map(str::to_lowercase).unwrap_or_default(),
                fixed: first.get("patched_versions").and_then(Value::as_str).unwrap_or_default().trim().to_string(),
                credit: Credit::new("GitHub Advisory Database", link, CC_BY_4, matched),
                id,
            })
        })
        .collect()
}

/// Whether `version` is in a range as GitHub writes one: `< 2.3.1`, `>= 1.0, < 2.3.1`,
/// `= 1.2.0`. A version or a range that cannot be read is taken to be outside it:
/// nothing is said that is not known.
pub fn within(version: &str, range: &str) -> bool {
    use std::cmp::Ordering::{Equal, Greater, Less};
    let version = version.trim().trim_start_matches(['v', 'V']);
    let parts: Vec<&str> = range.split(',').map(str::trim).filter(|part| !part.is_empty()).collect();
    !parts.is_empty()
        && parts.iter().all(|part| {
            let (operator, bound) = [">=", "<=", ">", "<", "="]
                .iter()
                .find_map(|op| part.strip_prefix(op).map(|rest| (*op, rest.trim().trim_start_matches(['v', 'V']))))
                .unwrap_or(("=", part));
            match crate::version::compare(version, bound) {
                Some(order) => match operator {
                    ">=" => order != Less,
                    "<=" => order != Greater,
                    ">" => order == Greater,
                    "<" => order == Less,
                    _ => order == Equal,
                },
                None => false,
            }
        })
}
