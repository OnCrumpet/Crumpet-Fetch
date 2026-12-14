//! PCGamingWiki: what a game on a PC does with a controller, a wide screen and saves in
//! the cloud, its copy protection by store, and whether it has a Linux version.
//!
//! * `GET https://www.pcgamingwiki.com/w/api.php?action=idlookup&field=steamappid&value={id}`
//!   (or `field=gogid`): the page of a game by its store id.
//! * `GET …/api.php?action=parse&page={page}&prop=wikitext`: the page's own text, whose
//!   templates hold the facts (`|controller support = true`).
//!
//! The page is the one Wikidata names, else the one its Steam or GOG id leads to, and
//! the page must name the same Steam id where one is known. PCGamingWiki's tables
//! (Cargo) would be the tidier way, but since its move in August 2026 they answer only
//! a signed-in account, which an app on everyone's device cannot have. It asks for at
//! most 60 requests a minute and a client named with a way to reach its makers.
//!
//! Its content is CC BY-NC-SA 3.0: credited, linked, and not for commercial use.
//! [Whether showing it beside links that earn the store money counts as commercial use
//! is for the maintainer to decide.]
//!
//! [Run against pcgamingwiki.com on 2026-12-13 for Cyberpunk 2077 and Hades.]

use super::{Credit, Ids, Matched, CC_BY_NC_SA_3};
use crate::error::{Error, Result};
use crate::http::{url_encode, Http};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const API: &str = "https://www.pcgamingwiki.com/w/api.php";

// The page's own names for what is read.
const CONTROLLER: &str = "controller support"; // (not shown)
const FULL_CONTROLLER: &str = "full controller"; // (not shown)
const CLOUD_TEMPLATE: &str = "{{Save game cloud syncing"; // (not shown)

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameFacts {
    /// The page's name ("Cyberpunk 2077").
    pub page: String,
    /// "full", "partial", "none", or empty where the page does not say.
    pub controller: String,
    /// Wide screens (21:9): "true", "false", "limited", "hackable", "n/a", or empty.
    pub ultrawide: String,
    /// The services its saves are kept in ("Steam Cloud", "GOG Galaxy").
    pub cloud_saves: Vec<String>,
    /// Copy protection by store: ("Steam", "DRM-free"), ("GOG.com", "DRM-free").
    pub drm: Vec<(String, String)>,
    /// It has a version made for Linux.
    pub linux: bool,
    pub credit: Credit,
}

/// The services in the page's "Save game cloud syncing" template, by its keys.
const CLOUD: [(&str, &str); 8] = [
    ("steam cloud", "Steam Cloud"),              // (not shown)
    ("gog galaxy", "GOG Galaxy"),                // (not shown)
    ("epic games launcher", "Epic Games Store"), // (not shown)
    ("xbox cloud", "Xbox"),                      // (not shown)
    ("ubisoft connect", "Ubisoft Connect"),      // (not shown)
    ("origin", "EA app"),                        // (not shown)
    ("discord", "Discord"),                      // (not shown)
    ("icloud", "iCloud"),                        // (not shown)
];

/// The page's facts, or `None` for a game PCGamingWiki has no page for.
pub fn facts(http: &dyn Http, ids: &Ids) -> Result<Option<GameFacts>> {
    let mut page = ids.pcgamingwiki.clone();
    if page.is_none() {
        let lookups = [("steamappid", &ids.steam), ("gogid", &ids.gog)];
        for (field, id) in lookups {
            let Some((id, matched)) = id else { continue };
            if !id.chars().all(|c| c.is_ascii_digit()) {
                continue;
            }
            let url = format!("{API}?action=idlookup&field={field}&value={id}&format=json&formatversion=2");
            let answer: Value = serde_json::from_str(&super::get(http, &url)?)?;
            if let Some(found) = looked_up(&answer) {
                page = Some((found, *matched));
                break;
            }
        }
    }
    let Some((page, matched)) = page else { return Ok(None) };
    let url = format!(
        "{API}?action=parse&page={}&prop=wikitext&format=json&formatversion=2",
        url_encode(&page.replace(' ', "_"))
    );
    let answer: Value = match super::get(http, &url) {
        Ok(text) => serde_json::from_str(&text)?,
        Err(Error::NotFound(_)) => return Ok(None),
        Err(e) => return Err(e),
    };
    let Some(text) = answer.pointer("/parse/wikitext").and_then(Value::as_str) else { return Ok(None) };
    let title = answer.pointer("/parse/title").and_then(Value::as_str).unwrap_or(&page).to_string();
    // The page must be about the same game: its Steam id, where both have one.
    if let Some((steam, _)) = &ids.steam {
        let says = template_value(text, "steam appid"); // (not shown)
        if says.is_some_and(|said| !said.split(',').any(|id| id.trim() == steam)) {
            return Ok(None);
        }
    }
    Ok(Some(read(text, &title, matched)))
}

/// The page `idlookup` found: `{"idlookup":[{"title":{"Page":"Cyberpunk 2077"}}]}`.
fn looked_up(answer: &Value) -> Option<String> {
    let first = answer.get("idlookup")?.as_array()?.first()?;
    let title = first.get("title")?;
    let page = title
        .as_str()
        .map(str::to_string)
        .or_else(|| title.as_object()?.values().find_map(|v| v.as_str().map(str::to_string)))?;
    (!page.trim().is_empty()).then_some(page)
}

/// A template's `|key = value` on the page: the value up to any comment.
fn template_value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    text.lines().find_map(|line| {
        let rest = line.trim_start().strip_prefix('|')?;
        let (name, value) = rest.split_once('=')?;
        (name.trim().eq_ignore_ascii_case(key))
            .then(|| value.split("<!--").next().unwrap_or("").split("<ref").next().unwrap_or("").trim())
    })
}

/// The facts on a page's text.
pub fn read(text: &str, page: &str, matched: Matched) -> GameFacts {
    let said = |key: &str| template_value(text, key).map(str::to_lowercase).unwrap_or_default();
    let controller = match (said(CONTROLLER).as_str(), said(FULL_CONTROLLER).as_str()) {
        // (not shown)
        ("true", "true") => "full",
        ("true", _) | ("limited", _) => "partial",
        ("false", _) => "none",
        _ => "",
    };
    let ultrawide = said("ultrawidescreen");
    let ultrawide = if ["true", "false", "limited", "hackable", "n/a"].contains(&ultrawide.as_str()) {
        ultrawide
    } else {
        String::new()
    };
    // The cloud's keys only inside its template: "origin" is a word elsewhere too.
    let cloud_block = text.split(CLOUD_TEMPLATE).nth(1).and_then(|rest| rest.split("}}").next()).unwrap_or("");
    let cloud_saves = CLOUD
        .iter()
        .filter(|(key, _)| template_value(cloud_block, key).is_some_and(|value| value.eq_ignore_ascii_case("true")))
        .map(|(_, name)| name.to_string())
        .collect();
    let mut drm: Vec<(String, String)> = Vec::new();
    for row in text.split("{{Availability/row").skip(1) {
        let row = row.split('\n').next().unwrap_or("");
        let fields: Vec<&str> = row.trim_start_matches('|').split('|').map(str::trim).collect();
        let (Some(store), Some(protection)) = (fields.first(), fields.get(2)) else { continue };
        if store.is_empty()
            || store.eq_ignore_ascii_case("retail")
            || protection.is_empty()
            || protection.contains("{{")
        {
            continue;
        }
        let protection = protection.trim_end_matches('*').trim();
        if protection.eq_ignore_ascii_case("unknown") {
            continue;
        }
        if !drm.iter().any(|(known, _)| known == store) {
            drm.push((store.to_string(), protection.to_string()));
        }
    }
    let linux = text.contains("{{Infobox game/row/date|Linux|") || text.contains("{{Infobox game/row/date|Linux |");
    GameFacts {
        controller: controller.to_string(),
        ultrawide,
        cloud_saves,
        drm,
        linux,
        credit: Credit::new(
            "PCGamingWiki",
            format!("https://www.pcgamingwiki.com/wiki/{}", url_encode(&page.replace(' ', "_"))),
            CC_BY_NC_SA_3,
            matched,
        ),
        page: page.to_string(),
    }
}
