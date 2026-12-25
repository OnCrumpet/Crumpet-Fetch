//! Xbox Cloud Gaming: games that run on Microsoft's computers and are played in a
//! browser, so on a device they were never made for.
//!
//! It takes an Xbox Game Pass membership, and the person signs in on Microsoft's own page.
//! Nothing is downloaded: a game is put among the device's apps the way a website is (see
//! [`super::web`]), and on a TV it opens in Crumpet Browser.
//!
//! Which games there are is in [`crate::gamepass`]; what is said of one is what the
//! Microsoft Store says of it. The list has only numbers, so to search it the names are
//! asked for once and kept, and after that only the names of games that are new to it.

use super::msstore::MicrosoftStore;
use super::Source;
use crate::asset::{AssetInfo, Format, TargetArch, TargetOs};
use crate::error::{Error, Result};
use crate::gamepass::{self, Game, List};
use crate::http::Http;
use crate::model::{AppId, AppSummary, Asset, Release, SourceKind};
use crate::platform::{FormFactor, Os, Platform};
use crate::shelves::Shelf;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// What is said of its price: the membership.
const INCLUDED: &str = "Included with Xbox Game Pass";

const NEW: Shelf = Shelf { key: "new", title: "New in Xbox Cloud Gaming", per: 40, first: 1 };
const POPULAR: Shelf = Shelf { key: "top", title: "Popular in Xbox Cloud Gaming", per: 40, first: 1 };

pub struct XboxCloud {
    http: Arc<dyn Http>,
    store: MicrosoftStore,
    country: String,
    os: Os,
    tv: bool,
    /// Where the games' names are kept.
    kept: Option<PathBuf>,
    /// The names as last known. Held while they are asked for, so that two searches at
    /// once ask once.
    names: Mutex<Option<Vec<Game>>>,
}

/// Where a game is played. The name in it is for people: the number says which game.
/// [The form as Microsoft's own pages are listed in a search engine (2026-12-24); not
/// opened from here.]
pub fn address(id: &str, name: &str) -> String {
    let words: Vec<String> = name
        .split(|c: char| !c.is_alphanumeric())
        .map(|word| word.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_lowercase())
        .filter(|word| !word.is_empty())
        .collect();
    let slug = if words.is_empty() { "game".to_string() } else { words.join("-") };
    format!("https://www.xbox.com/play/games/{}/{id}", slug.chars().take(80).collect::<String>())
}

/// The game an address made by [`address`] is of.
pub fn game_at(url: &str) -> Option<AppId> {
    let id = url.strip_prefix("https://www.xbox.com/play/games/")?.split('/').nth(1)?;
    crate::model::valid_key(SourceKind::XboxCloud, id).then(|| AppId::new(SourceKind::XboxCloud, id))
}

impl XboxCloud {
    pub fn new(http: Arc<dyn Http>, platform: &Platform) -> XboxCloud {
        XboxCloud {
            store: MicrosoftStore::new(http.clone()),
            http,
            country: "US".to_string(),
            os: platform.os,
            tv: platform.os == Os::Linux && platform.form_factor == FormFactor::Tv,
            kept: None,
            names: Mutex::new(None),
        }
    }

    pub fn in_country(mut self, code: &str) -> Self {
        if let Some(country) = crate::region::country(code) {
            self.country = country;
        }
        self.store = self.store.in_country(code);
        self
    }

    pub fn kept_in(mut self, file: PathBuf) -> Self {
        self.kept = Some(file);
        self
    }

    /// The games in the cloud, by number.
    fn listed(&self) -> Result<Vec<String>> {
        gamepass::listed(&*self.http, List::Cloud, &self.country)
    }

    /// The same with their names, asking for those not known yet.
    fn games(&self) -> Result<Vec<Game>> {
        let ids = self.listed()?;
        let mut names = self.names.lock().unwrap_or_else(|gone| gone.into_inner());
        // (Of the names kept from before, those that no board had rated by then are asked
        // about again, once a run, or Family mode's age limit would hide them for good.)
        let first = names.is_none();
        let mut known = names.take().unwrap_or_else(|| self.read_names());
        let named = |known: &[Game], id: &str| known.iter().any(|game| game.id == id);
        let unnamed = ids.iter().filter(|id| !named(&known, id)).count();
        let settled = |id: &String| known.iter().any(|game| game.id == *id && !(first && game.ratings.is_empty()));
        let missing: Vec<String> = ids.iter().filter(|id| !settled(id)).cloned().collect();
        if !missing.is_empty() {
            match gamepass::games(&*self.http, &missing, &self.country) {
                Ok(more) if !more.is_empty() => {
                    known.retain(|game| !named(&more, &game.id));
                    known.extend(more);
                    if let (Some(file), Ok(text)) = (self.kept.as_deref(), serde_json::to_string(&known)) {
                        let _ = crate::published::keep(file, &text);
                    }
                }
                Ok(_) => {}
                // With the names of most of them, the few new ones can wait.
                Err(_) if unnamed * 10 < ids.len() => {
                    // (The first time is still to come: `known` is what the file has.)
                    let games = known.iter().filter(|game| ids.contains(&game.id)).cloned().collect();
                    *names = (!first).then_some(known);
                    return Ok(games);
                }
                Err(e) => {
                    *names = (!first).then_some(known);
                    return Err(e);
                }
            }
        }
        let games = known.iter().filter(|game| ids.contains(&game.id)).cloned().collect();
        *names = Some(known);
        Ok(games)
    }

    fn read_names(&self) -> Vec<Game> {
        let text = self.kept.as_deref().and_then(|file| std::fs::read_to_string(file).ok());
        text.and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
    }

    fn know_names(&self) -> bool {
        let names = self.names.lock().unwrap_or_else(|gone| gone.into_inner());
        match &*names {
            Some(names) => !names.is_empty(),
            None => self.kept.as_deref().is_some_and(std::path::Path::exists),
        }
    }

    fn as_cloud(&self, mut app: AppSummary) -> AppSummary {
        app.homepage = address(&app.id.key, &app.name);
        app.id.source = SourceKind::XboxCloud;
        app.price = Some(INCLUDED.to_string());
        app.discount = None;
        app.version = None;
        app.installed_size = None;
        app.install_label = Some(Format::WebApp.label().to_string());
        app.categories = vec!["games"];
        // Microsoft: "Most games require a gamepad."
        // (news.xbox.com, "Getting started with Xbox Cloud Gaming", 2025-12-19)
        app.controls.gamepad = true;
        app
    }

    fn shown(&self, game: &Game) -> AppSummary {
        let mut app = AppSummary::new(AppId::new(SourceKind::XboxCloud, game.id.clone()), game.name.clone());
        app.icon_url = game.icon.clone();
        app.popularity = (game.rated > 0).then_some(game.rated);
        (app.min_age, app.adult) = crate::parental::age_in(&game.ratings, &self.country);
        self.as_cloud(app)
    }

    fn gone(&self) -> Error {
        Error::NotFound("This game is not in Xbox Cloud Gaming in your country.".to_string())
    }
}

impl Source for XboxCloud {
    fn kind(&self) -> SourceKind {
        SourceKind::XboxCloud
    }

    /// Wherever there is a browser to open it in, as for a website.
    fn available_on(&self, platform: &Platform) -> bool {
        matches!(platform.os, Os::Linux | Os::Windows | Os::MacOs | Os::Android)
    }

    fn search(&self, query: &str, limit: usize) -> Result<Vec<AppSummary>> {
        let words: Vec<String> = super::searched(query).split_whitespace().map(str::to_string).collect();
        if words.concat().chars().count() < 2 {
            return Ok(Vec::new());
        }
        let mut hits: Vec<Game> = self
            .games()?
            .into_iter()
            .filter(|game| {
                let name = super::searched(&game.name);
                words.iter().all(|word| name.contains(word.as_str()))
            })
            .collect();
        hits.sort_by_key(|game| std::cmp::Reverse(game.rated));
        Ok(hits.iter().take(limit.max(1)).map(|game| self.shown(game)).collect())
    }

    fn search_hits_are_final(&self) -> Option<&'static str> {
        Some(Format::WebApp.label())
    }

    fn summary(&self, key: &str) -> Result<AppSummary> {
        if !self.listed()?.iter().any(|id| id == key) {
            return Err(self.gone());
        }
        Ok(self.as_cloud(self.store.summary(key)?))
    }

    fn about(&self, key: &str) -> Result<Option<String>> {
        self.store.about(key)
    }

    fn pictures(&self, key: &str) -> Vec<String> {
        self.store.pictures(key)
    }

    /// The most popular are listed once the names are known anyway: they are not asked
    /// for only to fill the end of a home page.
    fn shelves(&self) -> Vec<Shelf> {
        if self.know_names() {
            vec![NEW, POPULAR]
        } else {
            vec![NEW]
        }
    }

    fn shelf(&self, key: &str, page: usize) -> Result<Option<(Vec<AppSummary>, bool)>> {
        let (all, per) = match key {
            "new" if page == 1 => {
                let cloud = self.listed()?;
                let mut new = gamepass::listed(&*self.http, List::XboxNew, &self.country)?;
                new.retain(|id| cloud.contains(id));
                (gamepass::games(&*self.http, &new, &self.country)?, new.len().max(1))
            }
            "top" => {
                let mut games = self.games()?;
                games.sort_by_key(|game| std::cmp::Reverse(game.rated));
                (games, POPULAR.per)
            }
            _ => return Ok(None),
        };
        let start = page.saturating_sub(1) * per;
        let some: Vec<AppSummary> = all.iter().skip(start).take(per).map(|game| self.shown(game)).collect();
        Ok((!some.is_empty()).then_some((some, start + per >= all.len())))
    }

    fn releases(&self, key: &str) -> Result<Vec<Release>> {
        let app = self.summary(key)?;
        Ok(vec![Release {
            version: "web".to_string(),
            published: String::new(),
            prerelease: false,
            downloads: None,
            notes: "This game runs on Microsoft's computers and is played in your browser. You need an Xbox Game Pass membership that has it, and for most games a controller. Nothing is downloaded, and it can be removed again from your library.".to_string(),
            assets: vec![Asset {
                name: app.name,
                size: 0,
                url: app.homepage,
                digest: None,
                info: Some(AssetInfo {
                    format: Format::WebApp,
                    os: TargetOs::Known(self.os),
                    arch: TargetArch::Any,
                    libc: None,
                    tv: self.tv,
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
    use crate::gamepass::tests::{xbox, Xbox};

    fn cloud(web: &Arc<Xbox>, file: Option<PathBuf>) -> XboxCloud {
        let source = XboxCloud::new(web.clone(), &Platform::preset("linux-x64-debian").unwrap());
        match file {
            Some(file) => source.kept_in(file),
            None => source,
        }
    }

    #[test]
    fn a_game_in_the_cloud_is_found_by_name_and_its_name_is_asked_for_once() {
        let web = xbox();
        let folder = std::env::temp_dir().join(format!("crumpet-xcloud-{}", std::process::id()));
        let file = folder.join("names.json");
        let source = cloud(&web, Some(file.clone()));
        assert_eq!(source.shelves(), [NEW], "names are not asked for to fill a page");
        let found = source.search("orchard", 10).unwrap();
        assert_eq!(found[0].id.to_string(), "xcloud:9AAAAAAAAAA2");
        assert_eq!(found[0].price.as_deref(), Some(INCLUDED));
        assert_eq!(found[0].min_age, Some(13), "by the country's own board");
        assert_eq!(found[0].homepage, "https://www.xbox.com/play/games/night-orchard/9AAAAAAAAAA2");
        assert!(source.search("lanterns", 10).unwrap().is_empty(), "only on PCs and the Xbox");
        // The next start reads them from the file.
        cloud(&web, Some(file)).search("copper", 10).unwrap();
        let asked = web.asked.lock().unwrap();
        assert_eq!(asked.iter().filter(|url| url.contains("displaycatalog")).count(), 1, "{asked:?}");
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// Kept while no board had rated it, a game is asked about again at the next start, and
    /// one that was rated is not.
    #[test]
    fn a_game_kept_without_a_rating_is_asked_about_again() {
        let web = xbox();
        let folder = std::env::temp_dir().join(format!("crumpet-xcloud-unrated-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("names.json");
        std::fs::write(
            &file,
            r#"[{"id":"9AAAAAAAAAA2","name":"Night Orchard","icon":null,"rated":900},
                {"id":"9AAAAAAAAAA1","name":"Copper Tides","icon":null,"rated":12,"ratings":[{"board":"ESRB","age":10}]}]"#,
        )
        .unwrap();
        // Where Microsoft does not answer, it is still found, by the name kept.
        let kept = std::fs::read_to_string(&file).unwrap();
        *web.silent.lock().unwrap() = true;
        let source = cloud(&web, Some(file.clone()));
        assert_eq!(source.search("orchard", 10).unwrap()[0].min_age, None);
        *web.silent.lock().unwrap() = false;
        assert_eq!(std::fs::read_to_string(&file).unwrap(), kept);
        // And asked about again once it does, without starting anew.
        assert_eq!(source.search("orchard", 10).unwrap()[0].min_age, Some(13));
        assert_eq!(source.search("copper", 10).unwrap()[0].min_age, Some(10));
        let asked = web.asked.lock().unwrap();
        assert!(!asked.iter().any(|url| url.contains("displaycatalog") && url.contains("9AAAAAAAAAA1")), "{asked:?}");
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn the_new_shelf_has_only_what_is_in_the_cloud() {
        let source = cloud(&xbox(), None);
        let (apps, last) = source.shelf("new", 1).unwrap().unwrap();
        assert_eq!(apps.iter().map(|app| app.name.as_str()).collect::<Vec<_>>(), ["Night Orchard"]);
        assert!(last);
        assert!(source.shelf("new", 2).unwrap().is_none());
        let (apps, _) = source.shelf("top", 1).unwrap().unwrap();
        assert_eq!(apps[0].name, "Night Orchard", "the most rated first");
    }

    #[test]
    fn a_game_that_is_not_in_the_cloud_here_is_not_offered() {
        let source = cloud(&xbox(), None).in_country("AE");
        assert!(source.search("orchard", 10).unwrap().is_empty());
        assert!(matches!(source.releases("9AAAAAAAAAA2"), Err(Error::NotFound(_))));
    }

    #[test]
    fn the_address_says_which_game_it_is_of() {
        let url = address("9AAAAAAAAAA1", "Copper Tides™: It's Back / 2");
        assert_eq!(url, "https://www.xbox.com/play/games/copper-tides-it-s-back-2/9AAAAAAAAAA1");
        assert_eq!(game_at(&url).unwrap().to_string(), "xcloud:9AAAAAAAAAA1");
        assert_eq!(game_at(&address("9AAAAAAAAAA1", "霧の庭")).unwrap().key, "9AAAAAAAAAA1");
        assert_eq!(crate::source::in_a_browser("xcloud:9AAAAAAAAAA1", "Copper Tides™: It's Back / 2"), Some(url));
        assert_eq!(crate::source::in_a_browser("web:tsn.ca", "TSN").as_deref(), Some("https://tsn.ca/live"));
        assert_eq!(crate::source::in_a_browser("steam:400", "Portal"), None);
        assert_eq!(game_at("https://www.xbox.com/play"), None);
        assert_eq!(game_at("https://www.xbox.com.example/play/games/a/9AAAAAAAAAA1"), None);
    }
}
