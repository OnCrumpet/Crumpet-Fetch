use super::*;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// A stand-in for the website, with made-up games in the shape its list had on 2026-12-29.
struct Web {
    list: Mutex<String>,
    silent: AtomicBool,
    asked: AtomicUsize,
}

impl Http for Web {
    fn get(&self, url: &str) -> Result<String> {
        assert_eq!(url, LIST, "nothing else is ever asked for");
        self.asked.fetch_add(1, Ordering::Relaxed);
        match self.silent.load(Ordering::Relaxed) {
            true => Err(Error::Network(url.to_string())),
            false => Ok(self.list.lock().unwrap().clone()),
        }
    }
    fn download(&self, _: &str, _: &std::path::Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        Err(Error::Cancelled)
    }
}

fn game(id: u64, title: &str, genre: &str, platform: &str, date: &str) -> serde_json::Value {
    let word = title.to_lowercase().replace([' ', '\n'], "-");
    serde_json::json!({
        "id": id,
        "title": title,
        "thumbnail": format!("https://www.freetogame.com/g/{id}/thumbnail.jpg"),
        "short_description": format!("{title} is played with others."),
        "game_url": format!("https://www.freetogame.com/open/{word}"),
        "genre": genre,
        "platform": platform,
        "publisher": "Harbour House",
        "developer": "Tern Works",
        "release_date": date,
        "freetogame_profile_url": format!("https://www.freetogame.com/{word}"),
    })
}

fn games() -> Vec<serde_json::Value> {
    vec![
        game(1, "Glasswing", "Shooter", "PC (Windows)", "2024-03-01"),
        game(2, "Tidewater", " MMORPG", "Web Browser", "2021-05-06"),
        game(3, "Glasswing Fields", "Strategy", "PC (Windows), Web Browser", "2026-01-02"),
    ]
}

fn web(list: Vec<serde_json::Value>) -> Arc<Web> {
    let list = Mutex::new(serde_json::Value::Array(list).to_string());
    Arc::new(Web { list, silent: AtomicBool::new(false), asked: AtomicUsize::new(0) })
}

fn on(preset: &str, web: &Arc<Web>) -> FreeToGame {
    FreeToGame::new(web.clone(), &Platform::preset(preset).unwrap())
}

fn names(apps: &[AppSummary]) -> Vec<&str> {
    apps.iter().map(|app| app.name.as_str()).collect()
}

const WINDOWS: &str = "windows-x64";
const LINUX: &str = "linux-x64-debian";

#[test]
fn a_game_is_found_with_its_kind_its_picture_and_its_day() {
    let source = on(WINDOWS, &web(games()));
    let hits = source.search("glasswing", 10).unwrap();
    assert_eq!(names(&hits), ["Glasswing", "Glasswing Fields"]);
    let first = &hits[0];
    assert_eq!(first.id.to_string(), "freetogame:1");
    assert_eq!((first.author.as_str(), first.game_kind), ("Tern Works", Some("shooter")));
    assert_eq!(first.icon_url.as_deref(), Some("https://www.freetogame.com/g/1/thumbnail.jpg"));
    assert_eq!((first.min_age, first.adult, first.restricted), (None, false, false));
    assert_eq!(source.summary("2").unwrap().game_kind, Some("rpg"), "with a space before its genre");
    assert_eq!(source.standing("1", "en").released, "2024-03-01");
    assert_eq!(source.tags("2"), ["MMORPG", "Browser game"]);
    assert_eq!(source.tags("1"), ["Shooter"]);
}

#[test]
fn a_game_for_windows_is_shown_on_windows_only() {
    let source = on(LINUX, &web(games()));
    assert_eq!(names(&source.search("glasswing", 10).unwrap()), ["Glasswing Fields"]);
    assert_eq!(source.shelves(), [BROWSER]);
    let systems = |source: &FreeToGame, key: &str| -> Vec<TargetOs> {
        source.releases(key).unwrap()[0].assets.iter().map(|asset| asset.info.as_ref().unwrap().os.clone()).collect()
    };
    // (Opened by a link all the same, it says which system it is for.)
    assert_eq!(systems(&source, "1"), [TargetOs::Known(Os::Windows)]);
    assert_eq!(systems(&source, "3"), [TargetOs::Known(Os::Linux), TargetOs::Known(Os::Windows)]);
    assert_eq!(systems(&on(WINDOWS, &web(games())), "3"), [TargetOs::Known(Os::Windows)], "once, not twice");
    assert!(!source.available_on(&Platform::preset("android-arm64").unwrap()));
}

/// The credit it asks for is a link to its own page, and its links that lead elsewhere by
/// way of others are never the button's.
#[test]
fn every_way_on_leads_to_the_games_page_there() {
    let mut list = games();
    list[0]["short_description"] = "See [this](https://elsewhere.example) <b>now</b>!".into();
    let source = on(WINDOWS, &web(list));
    let page = "https://www.freetogame.com/glasswing";
    assert_eq!(source.summary("1").unwrap().homepage, page);
    let releases = source.releases("1").unwrap();
    let asset = &releases[0].assets[0];
    assert_eq!(asset.url, page);
    let plan = crate::plan::plan(asset, asset.info.as_ref().unwrap(), &Platform::preset(WINDOWS).unwrap());
    assert_eq!((plan.action, plan.verb.as_str()), (crate::plan::Action::OpenStore, "See it on FreeToGame"));
    assert!(crate::plan::store_link_ok(page));
    for other in [
        "https://www.freetogame.com/open/glasswing",
        "https://www.freetogame.com/",
        "https://www.freetogame.com.example/a",
    ] {
        assert!(!page_ok(other) && !crate::plan::store_link_ok(other), "{other}");
    }
    assert_eq!(
        source.about("1").unwrap().unwrap(),
        "See this(https://elsewhere.example) bnow/b!\n\nListed on [FreeToGame.com](https://www.freetogame.com/glasswing)."
    );
}

#[test]
fn broken_and_hostile_entries_are_left_out_and_the_rest_kept() {
    let with = |field: &str, value: serde_json::Value| {
        let mut entry = game(9, "Broken", "Shooter", "Web Browser", "2024-01-01");
        entry[field] = value;
        entry
    };
    let mut list = vec![
        with("id", "nine".into()),
        with("title", " \u{7} ".into()),
        with("platform", "Abacus".into()),
        with("freetogame_profile_url", "https://elsewhere.example/broken".into()),
        with("freetogame_profile_url", "javascript:alert(1)".into()),
        serde_json::json!(null),
        serde_json::json!("Broken"),
    ];
    list.extend(games());
    // Twice under one number: the first counts.
    list.push(game(1, "Impostor", "Shooter", "Web Browser", "2024-01-01"));
    let mut odd = game(4, "Tidewater\nTwo", "", "Web Browser", "2015-00-00");
    odd["thumbnail"] = "https://elsewhere.example/g/4/pixel.gif".into();
    odd["developer"] = serde_json::Value::Null;
    odd["short_description"] = "long ".repeat(100_000).into();
    list.push(odd);
    let source = on(WINDOWS, &web(list));
    assert_eq!(source.games().unwrap().iter().map(|game| game.id.as_str()).collect::<Vec<_>>(), ["1", "2", "3", "4"]);
    let odd = source.find("4").unwrap();
    assert_eq!((odd.name.as_str(), odd.maker.as_str()), ("Tidewater Two", "Harbour House"));
    assert_eq!((odd.picture, odd.released.as_str(), odd.about.chars().count()), (None, "", 600));
    // Not a list, or an endless one.
    assert!(read("{\"status\": 0}").is_none() && read("<html>").is_none() && read("[]").is_none());
    let many: Vec<_> = (1..=6_000).map(|id| game(id, "Glasswing", "Shooter", "Web Browser", "2024-01-01")).collect();
    assert_eq!(read(&serde_json::Value::Array(many).to_string()).unwrap().len(), MOST_GAMES);
}

#[test]
fn the_list_is_asked_for_once_a_day_and_its_silence_is_quiet() {
    let folder = std::env::temp_dir().join(format!("crumpet-freetogame-{}", std::process::id()));
    let file = folder.join("freetogame.json");
    let web = web(games());
    let asked = || web.asked.load(Ordering::Relaxed);
    let start = || on(WINDOWS, &web).kept_in(file.clone());
    let source = start();
    assert_eq!(source.search("tidewater", 10).unwrap().len(), 1);
    assert_eq!(source.search("glasswing", 10).unwrap().len(), 2);
    start().search("tidewater", 10).unwrap();
    assert_eq!(asked(), 1, "the next start reads the file");
    // A day later it is asked again; without an answer, what is kept still serves.
    let written = std::fs::File::options().write(true).open(&file).unwrap();
    written.set_modified(SystemTime::now() - FRESH - Duration::from_secs(60)).unwrap();
    drop(written);
    web.silent.store(true, Ordering::Relaxed);
    let source = start();
    assert_eq!(source.search("tidewater", 10).unwrap().len(), 1);
    assert_eq!(source.search("tidewater", 10).unwrap().len(), 1);
    assert_eq!(asked(), 2, "and it is not asked again at once");
    // With nothing kept, a search finds nothing and says that it could not look.
    let _ = std::fs::remove_dir_all(&folder);
    let source = on(WINDOWS, &web);
    assert_eq!(source.search_in_full("tidewater", 10).unwrap(), (Vec::new(), false));
    assert!(source.shelf("new", 1).is_err(), "to be asked for again, not ended");
    assert_eq!(asked(), 3);
}

#[test]
fn the_newest_come_first_and_what_is_not_out_yet_waits() {
    let mut list = games();
    list.push(game(5, "Tomorrow", "Shooter", "Web Browser", "9998-01-01"));
    let source = on(WINDOWS, &web(list));
    let (new, last) = source.shelf("new", 1).unwrap().unwrap();
    assert_eq!((names(&new), last), (vec!["Glasswing Fields", "Glasswing", "Tidewater"], true));
    let (browser, _) = source.shelf("browser", 1).unwrap().unwrap();
    assert_eq!(names(&browser), ["Glasswing Fields", "Tidewater"]);
    assert!(source.shelf("new", 2).unwrap().is_none() && source.shelf("sale", 1).unwrap().is_none());
}

#[test]
fn games_for_adults_and_of_gambling_are_marked() {
    let genre = |genre: &str| {
        let shown = Entry::read(serde_json::from_value(game(1, "Glasswing", genre, "Web Browser", "")).unwrap());
        let shown = shown.unwrap().shown();
        (shown.adult, shown.restricted)
    };
    assert_eq!(genre("Adult"), (true, false));
    assert_eq!(genre("Casino Game"), (false, true));
    assert_eq!(genre("Card Game"), (false, false));
}

#[test]
fn a_game_whose_name_or_description_speaks_of_adult_things_is_marked() {
    let restricted = |title: &str, about: &str| {
        let mut one = game(1, "Glasswing", "Card Game", "Web Browser", "");
        (one["title"], one["short_description"]) = (title.into(), about.into());
        Entry::read(serde_json::from_value(one).unwrap()).unwrap().shown().restricted
    };
    assert!(restricted("Glasswing", "A hentai card game."));
    assert!(restricted("Hentai Glasswing", "A card game."));
    assert!(!restricted("Glasswing", "A card game."));
}

/// That each step of the way is held against what is said here is tested with the
/// connection itself (`http`).
#[test]
fn the_list_is_followed_to_no_other_address() {
    struct Asked(Mutex<Vec<bool>>);
    impl Http for Asked {
        fn get(&self, _: &str) -> Result<String> {
            panic!("asked without saying where it may lead")
        }
        fn get_only_now(&self, url: &str, fits: &dyn Fn(&str) -> bool, most: u64) -> Result<Vec<u8>> {
            assert_eq!((url, most), (LIST, MOST_BYTES));
            let ways = [
                LIST,
                "https://www.freetogame.com/api/v2/games",
                "http://www.freetogame.com/api/games",
                "https://www.freetogame.com.example.org/api/games",
                "https://www.freetogame.com@192.168.1.1/api/games",
                "https://192.168.1.1/",
                "http://127.0.0.1:8080/",
            ];
            *self.0.lock().unwrap() = ways.map(fits).to_vec();
            Err(Error::Cancelled)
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
    let web = Arc::new(Asked(Mutex::default()));
    assert!(FreeToGame::new(web.clone(), &Platform::preset(WINDOWS).unwrap()).games().is_err());
    assert_eq!(*web.0.lock().unwrap(), [true, true, false, false, false, false, false]);
}

#[test]
fn a_page_that_is_no_list_does_not_replace_the_kept_one_and_is_asked_for_again() {
    let folder = std::env::temp_dir().join(format!("crumpet-freetogame-page-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let file = folder.join("freetogame.json");
    let web = web(games());
    let start = || on(WINDOWS, &web).kept_in(file.clone());
    start().games().unwrap();
    let written = std::fs::File::options().write(true).open(&file).unwrap();
    written.set_modified(SystemTime::now() - FRESH - Duration::from_secs(60)).unwrap();
    drop(written);
    let list = web.list.lock().unwrap().clone();
    for page in ["<html>We are busy</html>", "[]", r#"{"status":0}"#] {
        *web.list.lock().unwrap() = page.to_string();
        assert_eq!(start().games().unwrap().len(), 3, "{page}");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), list, "{page}");
    }

    // The same start asks again once the ten minutes are over, and has the list of today.
    let source = start();
    source.games().unwrap();
    let asked = web.asked.load(Ordering::Relaxed);
    *web.list.lock().unwrap() = serde_json::json!([game(9, "Orchard", "Shooter", "Web Browser", "")]).to_string();
    assert_eq!(source.games().unwrap().len(), 3);
    assert_eq!(web.asked.load(Ordering::Relaxed), asked, "not at once");
    let until = |at: Instant| source.last.lock().unwrap().as_mut().map(|last| std::mem::replace(&mut last.until, at));
    assert!(until(Instant::now()).unwrap() <= Instant::now() + AGAIN);
    assert_eq!(source.games().unwrap()[0].name, "Orchard");
    let _ = std::fs::remove_dir_all(&folder);
}

/// Two games may have one name, and the list has nothing else to tell them by.
#[test]
fn a_game_is_never_joined_to_a_stores_by_its_name() {
    let ours = on(WINDOWS, &web(games())).summary("1").unwrap();
    for store in ["steam:4242", "epic:glasswing", "gog:4242", "msstore:9AAAAAAAAAA1", "winget:Tern.Glasswing"] {
        let mut theirs = ours.clone();
        theirs.id = AppId::parse(store).unwrap();
        assert!(!crate::merge::same_app(&ours, &theirs) && !crate::merge::same_app(&theirs, &ours), "{store}");
        assert!(!crate::merge::surely_same(&ours, &theirs), "{store}");
    }
}

/// Nobody rates its games: with an age chosen they are gone, and it is not asked for them.
#[test]
fn family_mode_with_an_age_shows_none_of_them() {
    let web = web(games());
    let sources: Vec<Arc<dyn Source>> = vec![Arc::new(on(WINDOWS, &web))];
    let platform = Platform::preset(WINDOWS).unwrap();
    let mut catalog = crate::Catalog::with_sources(platform, web.clone(), sources, Default::default());
    let found = |catalog: &crate::Catalog| catalog.search("tidewater").apps.len();
    catalog.parental.family_mode = true;
    catalog.parental.up_to_age = Some(12);
    assert_eq!((found(&catalog), web.asked.load(Ordering::Relaxed)), (0, 0));
    catalog.parental.up_to_age = None;
    assert_eq!(found(&catalog), 1, "without an age, as anything unrated");
}
