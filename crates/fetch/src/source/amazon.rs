//! Amazon Games: the games the person's own Amazon account owns there, most of them given
//! with Prime.
//!
//! Amazon shows its games to nobody who has not signed in, so there is no shop here to
//! look through: this source has what the account's own list says (see
//! `account::AmazonGame`), and nothing until somebody signs in. Nothing is fetched to
//! consult it.
//!
//! Every one of them is for Windows. On Linux they run through Proton.

use super::Source;
use crate::account::{amazon_download, AmazonGame};
use crate::asset::{AssetInfo, Format, TargetArch, TargetOs};
use crate::error::{Error, Result};
use crate::model::{AppId, AppSummary, Asset, Release, SourceKind};
use crate::platform::{Arch, Os, Platform};
use std::sync::{Arc, RwLock};

pub struct Amazon {
    owned: Arc<RwLock<Vec<AmazonGame>>>,
    os: Os,
    country: String,
}

/// What is said of one on Linux.
pub const ON_LINUX: &str = "Made for Windows: Amazon has no Linux version of it. It runs on Linux through Proton, which works for most games but not all.";

impl Amazon {
    /// `owned` is what the person's account owns, kept up to date by whoever signs in.
    pub fn new(owned: Arc<RwLock<Vec<AmazonGame>>>, platform: &Platform) -> Amazon {
        Amazon { owned, os: platform.os, country: "US".to_string() }
    }

    /// Whose board's rating counts (two letters, as in `CA`); anything that is not a country
    /// code leaves it as it was.
    pub fn in_country(mut self, code: &str) -> Self {
        if let Some(country) = crate::region::country(code) {
            self.country = country;
        }
        self
    }

    fn game(&self, key: &str) -> Result<AmazonGame> {
        let owned = self.owned.read().unwrap();
        owned
            .iter()
            .find(|game| game.key == key)
            .cloned()
            .ok_or_else(|| Error::NotFound("Sign in to Amazon to see this game.".to_string()))
    }
}

fn picture(url: &str) -> Option<String> {
    url.starts_with("https://").then(|| url.to_string())
}

fn summary(game: &AmazonGame, country: &str) -> AppSummary {
    let mut app = AppSummary::new(AppId::new(SourceKind::Amazon, game.key.clone()), game.title.clone());
    app.author = game.maker.clone();
    app.summary = game.about.lines().next().unwrap_or_default().chars().take(160).collect();
    app.icon_url = picture(&game.icon).or_else(|| picture(&game.wide));
    app.categories = vec!["games"];
    app.game_kind = game.genres.iter().find_map(|genre| crate::categories::map::game_kind(genre));
    (app.min_age, app.adult) = crate::parental::age_in(&game.ratings, country);
    app
}

impl Source for Amazon {
    fn kind(&self) -> SourceKind {
        SourceKind::Amazon
    }

    fn available_on(&self, platform: &Platform) -> bool {
        match platform.os {
            Os::Windows => true,
            Os::Linux => platform.arch == Arch::X86_64,
            _ => false,
        }
    }

    fn readable_on(&self, _: &Platform) -> bool {
        true
    }

    fn search(&self, query: &str, limit: usize) -> Result<Vec<AppSummary>> {
        let query = super::searched(query);
        let words: Vec<&str> = query.split_whitespace().collect();
        if words.concat().chars().count() < 2 {
            return Ok(Vec::new());
        }
        let owned = self.owned.read().unwrap();
        Ok(owned
            .iter()
            .filter(|game| {
                let title = super::searched(&game.title);
                words.iter().all(|word| title.contains(word))
            })
            .take(limit.max(1))
            .map(|game| summary(game, &self.country))
            .collect())
    }

    fn search_hits_are_final(&self) -> Option<&'static str> {
        Some("Amazon Games")
    }

    fn tags(&self, key: &str) -> Vec<String> {
        self.game(key).map(|game| game.genres).unwrap_or_default()
    }

    fn summary(&self, key: &str) -> Result<AppSummary> {
        let mut app = summary(&self.game(key)?, &self.country);
        app.warning = (self.os == Os::Linux).then(|| ON_LINUX.to_string());
        Ok(app)
    }

    fn about(&self, key: &str) -> Result<Option<String>> {
        Ok(Some(self.game(key)?.about).filter(|text| !text.trim().is_empty()))
    }

    fn page_art(&self, key: &str) -> crate::model::Art {
        let hero = self.game(key).ok().and_then(|game| picture(&game.wide));
        crate::model::Art { hero_large: hero.clone(), hero, poster: None }
    }

    fn pictures(&self, key: &str) -> Vec<String> {
        let shots = self.game(key).map(|game| game.pictures).unwrap_or_default();
        shots.iter().filter_map(|url| picture(url)).take(crate::screenshots::MAX_PICTURES).collect()
    }

    fn standing(&self, key: &str, _language: &str) -> crate::standing::Standing {
        let released = self.game(key).map(|game| game.released).unwrap_or_default();
        crate::standing::Standing { released, ..Default::default() }
    }

    /// Amazon's list says no version: one entry, what the account can download.
    fn releases(&self, key: &str) -> Result<Vec<Release>> {
        let game = self.game(key)?;
        Ok(vec![Release {
            version: "latest".to_string(),
            published: game.released,
            prerelease: false,
            downloads: None,
            notes: String::new(),
            assets: vec![Asset {
                name: "Amazon download".to_string(),
                size: 0,
                url: amazon_download(key),
                digest: None,
                info: Some(AssetInfo {
                    format: Format::AmazonGame,
                    os: TargetOs::Known(if self.os == Os::Linux { Os::Linux } else { Os::Windows }),
                    arch: TargetArch::Unknown,
                    libc: None,
                    tv: false,
                    debug: false,
                    android: None,
                }),
                adds_source: None,
                classic: false,
            }],
        }])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn amazon(owned: Vec<AmazonGame>) -> Amazon {
        Amazon::new(Arc::new(RwLock::new(owned)), &Platform::detect())
    }

    #[test]
    fn only_what_the_account_owns_is_here() {
        let game = AmazonGame {
            key: "0a1b-2c".into(),
            title: "Tidewater".into(),
            about: "Boats.\nMany of them.".into(),
            genres: vec!["Strategy".into()],
            icon: "http://example.org/not-secure.png".into(),
            wide: "https://example.org/wide.jpg".into(),
            ratings: vec![crate::parental::Rating { board: "USK".into(), age: 12 }],
            ..AmazonGame::default()
        };
        let source = amazon(vec![game]);
        let marked =
            AmazonGame { key: "0b".into(), title: "Miller’s Tides™ 3: The Isle".into(), ..Default::default() };
        for typed in ["miller's tides 3", "millers tides", "isle tides"] {
            assert_eq!(amazon(vec![marked.clone()]).search(typed, 5).unwrap().len(), 1, "{typed}");
        }
        let found = source.search("tide", 5).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].summary.as_str(), found[0].game_kind), ("Boats.", Some("strategy")));
        assert_eq!((found[0].min_age, found[0].adult), (Some(12), false));
        // The board of the person's own country is the one that counts.
        let boards =
            [("USK", 16), ("ESRB", 13)].map(|(board, age)| crate::parental::Rating { board: board.into(), age });
        let rated = AmazonGame { key: "0a".into(), title: "Tide".into(), ratings: boards.into(), ..Default::default() };
        let age = |country| amazon(vec![rated.clone()]).in_country(country).search("tide", 5).unwrap()[0].min_age;
        assert_eq!((age("de"), age("us")), (Some(16), Some(13)));
        assert_eq!(found[0].icon_url.as_deref(), Some("https://example.org/wide.jpg"));
        assert!(source.search("t", 5).unwrap().is_empty() && source.search("orchard", 5).unwrap().is_empty());
        let release = source.releases("0a1b-2c").unwrap().remove(0);
        assert_eq!(crate::account::amazon_key_in(&release.assets[0].url), Some("0a1b-2c"));
        assert!(source.summary("elsewhere").unwrap_err().to_string().contains("Sign in to Amazon"));
        assert!(amazon(Vec::new()).search("tide", 5).unwrap().is_empty());
    }
}
