//! Games played through their maker's own launcher: Battle.net, Ubisoft Connect, the EA
//! app, Rockstar's (see [`crate::launchers`] for the list and where it comes from).
//!
//! Nothing here downloads or signs in: the launcher does both. Crumpet Market shows the
//! game beside the same one at other stores, and opens the launcher on it.
//!
//! Where a game is sold at Steam too, what is said of it and its pictures are Steam's. The
//! others have their name and their kind, and no picture.

use super::steam::Steam;
use super::Source;
use crate::asset::{AssetInfo, Format, TargetArch, TargetOs};
use crate::error::{Error, Result};
use crate::http::Http;
use crate::launchers::{self, Game, Launcher};
use crate::model::{AppId, AppSummary, Art, Asset, Release, SourceKind};
use crate::platform::{Arch, Os, Platform};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub struct Launchers {
    http: Arc<dyn Http>,
    /// What came with this version is added to the published list.
    bundled: bool,
    /// Where the list that last worked is kept, for a start without a network.
    kept: Option<PathBuf>,
    steam: Steam,
    os: Os,
    /// The list as last put together, and when: a page asks for it a dozen times over.
    last: Mutex<Option<(Instant, Vec<Launcher>)>>,
}

/// For how long the list is not asked for again.
const FRESH: Duration = Duration::from_secs(600);

/// What is said of one on Linux.
pub const ON_LINUX: &str = "Made for Windows: its launcher and the game run on Linux through Proton, which works for most games but not all. An update of the launcher can stop it until Proton catches up.";

impl Launchers {
    pub fn new(http: Arc<dyn Http>, platform: &Platform) -> Launchers {
        let steam = Steam::new(http.clone(), platform);
        Launchers { http, bundled: true, kept: None, steam, os: platform.os, last: Mutex::new(None) }
    }

    /// Whose board's rating counts, and the catalog's word on whether ages matter (see
    /// `Steam::rating_for`).
    pub fn rated_in(mut self, country: &str, ages_matter: Arc<std::sync::atomic::AtomicBool>) -> Launchers {
        self.steam = self.steam.in_country(country).rating_for(ages_matter);
        self
    }

    pub fn kept_in(mut self, file: PathBuf) -> Launchers {
        self.kept = Some(file);
        self
    }

    /// The published list alone: for the demo, whose games are all made up.
    pub fn without_bundled(mut self) -> Launchers {
        self.bundled = false;
        self
    }

    /// Every launcher known here with its games: as published, else as it last was, else
    /// as it came with this version, each launcher by itself.
    fn all(&self) -> Vec<Launcher> {
        let mut last = self.last.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, all)) = last.as_ref().filter(|(at, _)| at.elapsed() < FRESH) {
            return all.clone();
        }
        let all = self.read();
        *last = Some((Instant::now(), all.clone()));
        all
    }

    fn read(&self) -> Vec<Launcher> {
        let kept: Vec<Launcher> = self
            .kept
            .as_deref()
            .and_then(|file| std::fs::read_to_string(file).ok())
            .and_then(|text| launchers::listed(&text, crate::published::VERSION))
            .map(|list| list.chosen)
            .unwrap_or_default();
        let listed =
            self.http.get(launchers::SHARED).ok().and_then(|text| launchers::listed(&text, crate::published::VERSION));
        let mut all = crate::published::with_last_good(listed.as_ref(), &kept, |one| &one.id);
        if let Some(file) = self.kept.as_deref().filter(|_| listed.is_some() && all != kept) {
            let _ = crate::published::keep(file, &launchers::as_text(&all));
        }
        let left_out = listed.map(|list| list.left_out).unwrap_or_default();
        for one in launchers::bundled() {
            if self.bundled && !all.iter().any(|had| had.id == one.id) && !left_out.contains(&one.id) {
                all.push(one);
            }
        }
        all
    }

    fn find(&self, key: &str) -> Result<(Launcher, Game)> {
        self.all()
            .into_iter()
            .find_map(|launcher| {
                let id = key.strip_prefix(&launcher.id)?.strip_prefix('/')?;
                let game = launcher.games.iter().find(|game| game.id == id)?.clone();
                Some((launcher, game))
            })
            .ok_or_else(|| Error::NotFound("This game is no longer on the list of launchers' games.".to_string()))
    }

    /// Its number at Steam, for what Steam says of it.
    fn at_steam(&self, key: &str) -> Option<String> {
        self.find(key).ok().map(|(_, game)| game.steam).filter(|number| !number.is_empty())
    }

    fn here(&self, game: &Game) -> bool {
        self.os != Os::MacOs || game.mac
    }

    fn summary_of(&self, launcher: &Launcher, game: &Game) -> AppSummary {
        let key = format!("{}/{}", launcher.id, game.id); // (not shown)
        let mut app = AppSummary::new(AppId::new(SourceKind::Launchers, key), game.name.clone());
        app.author = launcher.maker.clone();
        app.origin = Some(launcher.name.clone());
        app.categories = vec!["games"];
        app.game_kind = crate::categories::GAME_KINDS.iter().map(|kind| kind.key).find(|key| *key == game.kind);
        launchers::note_at_steam(&app.id.key, &game.steam);
        app.price = game.free.then(|| "Free".to_string()); // (not shown)
        app
    }
}

impl Source for Launchers {
    fn kind(&self) -> SourceKind {
        SourceKind::Launchers
    }

    fn available_on(&self, platform: &Platform) -> bool {
        match platform.os {
            Os::Windows | Os::MacOs => true,
            Os::Linux => platform.arch == Arch::X86_64,
            _ => false,
        }
    }

    fn search(&self, query: &str, limit: usize) -> Result<Vec<AppSummary>> {
        let words: Vec<String> = super::searched(query).split_whitespace().map(str::to_string).collect();
        if words.concat().chars().count() < 2 {
            return Ok(Vec::new());
        }
        let mut hits = Vec::new();
        for launcher in self.all() {
            for game in launcher.games.iter().filter(|game| self.here(game)) {
                // (By its launcher's name and its maker's too: "ubisoft" finds them all.)
                let text = super::searched(&format!("{} {} {}", game.name, launcher.name, launcher.maker));
                if words.iter().all(|word| text.contains(word.as_str())) {
                    hits.push((self.summary_of(&launcher, game), game.steam.clone()));
                }
            }
        }
        hits.truncate(limit.max(1));
        self.steam.rate(&mut hits);
        Ok(hits.into_iter().map(|(app, _)| app).collect())
    }

    fn search_hits_are_final(&self) -> Option<&'static str> {
        Some(Format::LauncherGame.label())
    }

    fn summary(&self, key: &str) -> Result<AppSummary> {
        let (launcher, game) = self.find(key)?;
        let mut app = self.summary_of(&launcher, &game);
        app.warning = (self.os == Os::Linux).then(|| ON_LINUX.to_string());
        if let Some(steam) = (!game.steam.is_empty()).then(|| self.steam.summary(&game.steam).ok()).flatten() {
            app.summary = steam.summary;
            app.icon_url = steam.icon_url;
            app.adult = steam.adult;
            app.min_age = steam.min_age;
            app.controls = steam.controls;
        }
        Ok(app)
    }

    fn art(&self, keys: &[String]) -> Vec<(String, String)> {
        let sold: Vec<(String, String)> =
            keys.iter().filter_map(|key| self.at_steam(key).map(|number| (number, key.clone()))).collect();
        if sold.is_empty() {
            return Vec::new();
        }
        let numbers: Vec<String> = sold.iter().map(|(number, _)| number.clone()).collect();
        let pictures = self.steam.art(&numbers);
        let own = |number: &String| sold.iter().find(|(one, _)| one == number).map(|(_, key)| key.clone());
        pictures.into_iter().filter_map(|(number, url)| own(&number).map(|key| (key, url))).collect()
    }

    fn about(&self, key: &str) -> Result<Option<String>> {
        self.at_steam(key).map_or(Ok(None), |number| self.steam.about(&number))
    }

    fn page_art(&self, key: &str) -> Art {
        self.at_steam(key).map(|number| self.steam.page_art(&number)).unwrap_or_default()
    }

    fn pictures(&self, key: &str) -> Vec<String> {
        self.at_steam(key).map(|number| self.steam.pictures(&number)).unwrap_or_default()
    }

    fn tags(&self, key: &str) -> Vec<String> {
        self.at_steam(key).map(|number| self.steam.tags(&number)).unwrap_or_default()
    }

    /// One entry: the launcher, opened on the game. The list says no version.
    fn releases(&self, key: &str) -> Result<Vec<Release>> {
        let (launcher, game) = self.find(key)?;
        // (Where it has no version for this system, the one it has is said, for the page to
        // give the reason.)
        let os = if self.here(&game) { self.os } else { Os::Windows };
        Ok(vec![Release {
            version: "latest".to_string(),
            published: String::new(),
            prerelease: false,
            downloads: None,
            notes: String::new(),
            assets: vec![Asset {
                name: launcher.name,
                size: 0,
                url: launchers::address(&launcher.id, &game.code),
                digest: None,
                info: Some(AssetInfo {
                    format: Format::LauncherGame,
                    os: TargetOs::Known(os),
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

    /// A web with nothing on it but the list, where there is one.
    struct Web(Option<&'static str>);
    impl Http for Web {
        fn get(&self, url: &str) -> Result<String> {
            match self.0 {
                Some(list) if url == launchers::SHARED => Ok(list.to_string()),
                // Steam's word on Far Cry 6, and on nothing else.
                _ if url.contains("GetItems") && url.contains("2369390") => {
                    Ok(r#"{"response":{"store_items":[{"appid":2369390,"game_rating":{"rating":"m","agency":1}}]}}"#
                        .into())
                }
                _ => Err(Error::NotFound(url.to_string())),
            }
        }
        fn download(
            &self,
            _: &str,
            _: &std::path::Path,
            _: &mut dyn FnMut(u64, Option<u64>) -> bool,
        ) -> Result<String> {
            Err(Error::Cancelled)
        }
    }

    fn on(preset: &str, web: Web) -> Launchers {
        Launchers::new(Arc::new(web), &Platform::preset(preset).unwrap())
    }

    #[test]
    fn a_game_is_found_by_its_name_or_its_launchers_and_opened_there() {
        let source = on("linux-x64-arch", Web(None));
        let hits = source.search("hearthstone", 5).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].id.to_string(), "launcher:battle-net/hearthstone");
        assert_eq!((hits[0].origin.as_deref(), hits[0].price.as_deref()), (Some("Battle.net"), Some("Free")));
        for typed in ["assassin's creed", "assassin’s creed", "assassins creed"] {
            assert!(!source.search(typed, 5).unwrap().is_empty(), "{typed}");
        }
        assert!(source.search("ubisoft", 50).unwrap().len() > 10);
        assert!(source.search("h", 5).unwrap().is_empty());
        let asset = source.releases("battle-net/hearthstone").unwrap().remove(0).assets.remove(0);
        assert_eq!(asset.url, "crumpet-launcher:battle-net/WTCG");
        assert!(source.summary("battle-net/hearthstone").unwrap().warning.is_some());
        assert!(matches!(source.summary("battle-net/nothing"), Err(Error::NotFound(_))));
    }

    #[test]
    fn a_game_is_rated_as_at_steam_and_one_that_is_not_there_is_for_nobody_yet() {
        let source = on("windows-x64", Web(None)).rated_in("US", Default::default());
        let rated = |name: &str| source.search(name, 5).unwrap().remove(0);
        assert_eq!(rated("far cry 6").min_age, Some(17));
        assert_eq!(rated("hearthstone").min_age, None);
        let sixteen = crate::parental::Policy { family_mode: true, adult_on_home: false, up_to_age: Some(16) };
        assert!(sixteen.too_old(&rated("far cry 6")) && sixteen.too_old(&rated("hearthstone")));
        // Steam does not answer about this one: where ages matter it is taken to be for adults.
        assert_eq!(rated("assassin's creed valhalla").min_age, None);
        let careful = on("windows-x64", Web(None)).rated_in("US", Arc::new(true.into()));
        let rated = |name: &str| careful.search(name, 5).unwrap().remove(0).min_age;
        assert_eq!(rated("far cry 6"), Some(17));
        assert_eq!(rated("assassin's creed valhalla"), Some(18));
    }

    #[test]
    fn a_mac_is_offered_what_has_a_version_for_it() {
        let source = on("macos-arm64", Web(None));
        assert_eq!(source.search("hearthstone", 5).unwrap().len(), 1);
        assert!(source.search("diablo iv", 5).unwrap().is_empty());
        // Its page, reached by a link or a favourite, says that it is made for Windows.
        let made_for = |key: &str| source.releases(key).unwrap()[0].assets[0].info.as_ref().unwrap().os.clone();
        assert_eq!(made_for("battle-net/diablo-iv"), TargetOs::Known(Os::Windows));
        assert_eq!(made_for("battle-net/hearthstone"), TargetOs::Known(Os::MacOs));
        assert!(!source.available_on(&Platform::preset("android-arm64").unwrap()));
    }

    #[test]
    fn the_published_list_wins_and_what_it_does_not_have_comes_with_this_version() {
        const LIST: &str = r#"{"format":2,"launchers":[
            {"format":1,"id":"battle-net","name":"Battle.net","maker":"Blizzard","games":[{"id":"new-one","name":"A New One"}]},
            {"format":1,"id":"not-known","name":"Other","maker":"Other","games":[]}]}"#;
        let folder = std::env::temp_dir().join(format!("crumpet-launchers-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let kept = folder.join("launchers-kept.json");
        let source = on("windows-x64", Web(Some(LIST))).kept_in(kept.clone());
        assert_eq!(source.search("a new one", 5).unwrap().len(), 1);
        assert!(source.search("hearthstone", 5).unwrap().is_empty(), "the published list's own games");
        assert!(!source.search("far cry", 5).unwrap().is_empty(), "a launcher it leaves out");
        let offline = on("windows-x64", Web(None)).kept_in(kept);
        assert_eq!(offline.search("a new one", 5).unwrap().len(), 1, "kept for when there is no network");
        let _ = std::fs::remove_dir_all(&folder);
    }
}
