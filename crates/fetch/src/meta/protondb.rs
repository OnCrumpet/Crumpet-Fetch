//! ProtonDB: how a Windows game on Steam runs on Linux through Proton, as players
//! report it.
//!
//! * `GET https://www.protondb.com/api/v1/reports/summaries/{steam app id}.json`: the
//!   tier players' reports come to, the tier of recent ones, and how many there are.
//!
//! ProtonDB documents no interface for others: this is the one its own pages use, and
//! the one Fetch's Steam source already reads for a line on a game's page. It is read
//! loosely and nothing depends on it. ProtonDB's reports are published under the ODbL
//! (as monthly dumps of every report, too large to fetch on a device), so they are
//! credited to ProtonDB with that licence.
//!
//! [Run against protondb.com on 2026-12-13 for Hades (platinum, 765 reports) and
//! Cyberpunk 2077.]

use super::{Credit, Ids, ODBL};
use crate::error::{Error, Result};
use crate::http::Http;
use serde::{Deserialize, Serialize};

pub const API: &str = "https://www.protondb.com/api/v1";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proton {
    /// "platinum", "gold", "silver", "bronze", "borked"; or "pending" with too few
    /// reports to say.
    pub tier: String,
    /// The tier of recent reports, where it differs from the whole.
    pub trending: String,
    /// How many reports it rests on.
    pub reports: u32,
    pub credit: Credit,
}

#[derive(Deserialize)]
struct Summary {
    #[serde(default)]
    tier: String,
    #[serde(rename = "trendingTier", default)]
    trending: String,
    #[serde(default)]
    total: u32,
}

/// A tier as ProtonDB's own pages write it: "Gold". Empty for one it does not have,
/// and for "pending" (too few reports to say anything).
pub fn tier_label(tier: &str) -> &'static str {
    match tier {
        "platinum" => "Platinum",
        "gold" => "Gold",
        "silver" => "Silver",
        "bronze" => "Bronze",
        "borked" => "Borked",
        _ => "",
    }
}

/// ProtonDB's summary of a Steam game by its number alone (a card in a list, whose
/// page has not been gathered).
pub fn of_steam_game(http: &dyn Http, app: &str) -> Result<Option<Proton>> {
    let ids = Ids {
        steam: Some((app.to_string(), super::Matched::SteamId)),
        gog: None,
        repository: None,
        fdroid: None,
        repology: None,
        steamgriddb: None,
        itad: None,
    };
    summary(http, &ids)
}

const TIERS: [&str; 6] = ["platinum", "gold", "silver", "bronze", "borked", "pending"];

/// ProtonDB's summary of a Steam game, or `None` where it has no reports.
pub fn summary(http: &dyn Http, ids: &Ids) -> Result<Option<Proton>> {
    let Some((app, matched)) = &ids.steam else { return Ok(None) };
    if !app.chars().all(|c| c.is_ascii_digit()) {
        return Ok(None);
    }
    let text = match super::get(http, &format!("{API}/reports/summaries/{app}.json")) {
        Ok(text) => text,
        Err(Error::NotFound(_)) => return Ok(None),
        Err(e) => return Err(e),
    };
    let summary: Summary = serde_json::from_str(&text)?;
    if !TIERS.contains(&summary.tier.as_str()) || summary.total == 0 {
        return Ok(None);
    }
    let trending = Some(summary.trending).filter(|tier| TIERS.contains(&tier.as_str()) && *tier != summary.tier);
    Ok(Some(Proton {
        tier: summary.tier,
        trending: trending.unwrap_or_default(),
        reports: summary.total,
        credit: Credit::new("ProtonDB", format!("https://www.protondb.com/app/{app}"), ODBL, *matched),
    }))
}
