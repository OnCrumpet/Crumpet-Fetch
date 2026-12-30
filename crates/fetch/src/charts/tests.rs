use super::*;
use crate::error::{Error, Result};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// Flathub's and Homebrew's answers, in their form and with numbers of about their size.
#[derive(Default)]
struct Stores {
    asked: AtomicUsize,
    down: AtomicBool,
}

fn flathub_says() -> String {
    let apps: [(&str, &str, u64, &str, &str); 14] = [
        ("org.mozilla.firefox", "Firefox", 190_000, "network", "WebBrowser"),
        ("com.google.Chrome", "Google Chrome", 185_000, "network", "WebBrowser"),
        ("com.discordapp.Discord", "Discord", 150_000, "network", "InstantMessaging"),
        ("com.spotify.Client", "Spotify", 140_000, "audiovideo", "Music"),
        ("com.github.tchx84.Flatseal", "Flatseal", 135_000, "utility", ""),
        ("com.valvesoftware.Steam", "Steam", 130_000, "game", ""),
        ("org.videolan.VLC", "VLC", 120_000, "audiovideo", "Player"),
        ("com.obsproject.Studio", "OBS Studio", 90_000, "audiovideo", "Recorder"),
        ("org.libreoffice.LibreOffice", "LibreOffice", 80_000, "office", ""),
        ("org.gimp.GIMP", "GNU Image Manipulation Program", 70_000, "graphics", ""),
        ("io.freetubeapp.FreeTube", "FreeTube", 40_000, "network", "Video"),
        ("rocks.shy.VacuumTube", "VacuumTube", 25_000, "audiovideo", "Video"),
        ("io.missioncenter.MissionCenter", "Mission Center", 60_000, "utility", ""),
        ("org.example.Unheard", "Unheard Of", 50_000, "audiovideo", "Player"),
    ];
    let hits = apps.map(|(id, name, installs, main, sub)| {
        serde_json::json!({
            "app_id": id, "name": name, "summary": "About it.", "installs_last_month": installs,
            "main_categories": main, "sub_categories": [sub], "arches": ["x86_64"], "trending": 1.0,
            "icon": format!("https://dl.flathub.org/media/{id}.png"),
        })
    });
    serde_json::json!({ "hits": hits, "totalPages": 14 }).to_string()
}

impl Http for Stores {
    fn get(&self, url: &str) -> Result<String> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        if self.down.load(Ordering::SeqCst) {
            return Err(Error::NotFound(url.to_string()));
        }
        let casks = |numbers: [(&str, &str); 4]| {
            let items = numbers.map(|(cask, count)| serde_json::json!({ "cask": cask, "count": count }));
            Ok(serde_json::json!({ "items": items }).to_string())
        };
        match url {
            _ if url.starts_with("https://flathub.org/api/v2/collection/popular?") => Ok(flathub_says()),
            _ if url.ends_with("/cask-install/30d.json") => {
                casks([("google-chrome", "60,000"), ("spotify", "30,000"), ("vlc", "25,000"), ("obsidian", "20,000")])
            }
            _ if url.ends_with("/cask-install/90d.json") => {
                casks([("google-chrome", "120,000"), ("spotify", "60,000"), ("vlc", "50,000"), ("obsidian", "20,000")])
            }
            _ => Err(Error::NotFound(url.to_string())),
        }
    }

    fn download(&self, _: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        Err(Error::Cancelled)
    }
}

/// A folder of a test's own, gone when the test is over.
struct Folder(std::path::PathBuf);

impl Folder {
    fn new() -> Folder {
        static MADE: AtomicUsize = AtomicUsize::new(0);
        let nth = MADE.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("crumpet-charts-{}-{nth}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Folder(dir)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const BOTH: Ask = Ask { flathub: true, homebrew: true };
const NOW: u64 = 1_800_000_000;

/// The numbers above, for the tests of what is made of them.
pub(crate) fn told() -> Charts {
    let dir = Folder::new();
    Charts::load(&Stores::default(), &dir.0, "en", BOTH, NOW)
}

#[test]
fn what_everyone_uses_is_very_high_by_the_numbers_alone() {
    let charts = told();
    let score = |id: &str| charts.of(&AppId::parse(id).unwrap()).score;
    for id in ["web:youtube.com", "flathub:com.spotify.Client", "winget:VideoLAN.VLC"] {
        assert!(score(id) > 0.85, "{id}: {}", score(id));
    }
    // By whichever store's id it is asked after.
    assert_eq!(score("flathub:org.videolan.VLC"), score("brew:vlc"));
    // One store's word alone is worth less than several stores'.
    assert!(score("flathub:org.example.Unheard") < score("flathub:org.videolan.VLC"));
    assert!(score("flathub:org.example.Unheard") > 0.6);
    // Nobody has a number for it.
    assert_eq!(score("github:someone/something"), 0.0);
}

/// That people install FreeTube says they want YouTube. That YouTube is much visited
/// says nothing of how many use FreeTube.
#[test]
fn a_services_other_apps_speak_for_it_and_not_the_other_way_round() {
    let charts = told();
    let youtube = charts.of_site("youtube.com").score;
    let mut without = charts.kept.clone();
    without.flathub.retain(|app| !app.name.contains("Tube"));
    let without = Charts::from_kept(without).of_site("youtube.com").score;
    assert!(youtube > without, "{youtube} {without}");
    let freetube = charts.of_ids(["flathub:io.freetubeapp.FreeTube"]).score;
    assert!(freetube > 0.0 && freetube <= 0.7, "its own installs, at one store: {freetube}");
}

#[test]
fn each_store_is_measured_against_itself() {
    // The tenth highest is a full mark, and what is above it no more than that.
    assert_eq!(mark(500, 500), 1.0);
    assert_eq!(mark(5_000_000, 500), 1.0);
    assert!(mark(50, 500) > 0.5 && mark(50, 500) < 0.8, "a tenth as many is a step down");
    assert_eq!((mark(0, 500), mark(10, 0)), (0.0, 0.0));
    assert_eq!(tenth((1..=30).map(|n| n * 10)), 210);
    assert_eq!(tenth([7, 9].into_iter()), 7);
    assert_eq!(tenth(std::iter::empty()), 0);
    // The best place counts most, and a fourth adds nothing.
    assert!((score(&[1.0]) - 0.7).abs() < 0.001);
    assert!((score(&[0.0, 1.0, 1.0, 1.0, 1.0]) - 1.0).abs() < 0.001);
    assert_eq!(score(&[]), 0.0);
}

#[test]
fn a_first_start_with_no_network_has_the_bundled_numbers() {
    let charts = Charts::bundled();
    assert!(charts.of_site("youtube.com").score > 0.7);
    assert!(charts.flathub().is_empty());
    // Every line of the bundled list is one that can be read.
    let lines = include_str!("../../data/well-known.txt").lines().filter(|line| !line.starts_with('#')).count();
    assert_eq!(well_known().len(), lines);
    assert!(lines > 200, "{lines}");
}

/// What has no app at a store that counts is told by its website, and those as much
/// visited as each other by how widely they are known.
#[test]
fn a_service_with_no_store_to_count_it_stands_by_its_website() {
    let charts = Charts::bundled();
    let score = |id: &str| charts.of(&AppId::parse(id).unwrap()).score;
    for id in ["web:hulu.com", "web:peacocktv.com", "web:crunchyroll.com", "web:music.apple.com", "web:tunein.com"] {
        assert!(score(id) > 0.3, "{id}: {}", score(id));
    }
    assert!(score("web:netflix.com") > score("web:kick.com"), "both in the first thousand");
    assert!(score("web:kick.com") > score("web:tubitv.com"), "one in the first thousand, one in ten thousand");
    // Being known is no more than a help, and what two stores count goes first.
    assert!(told().of(&AppId::parse("flathub:org.videolan.VLC").unwrap()).score > score("web:bbc.com"));
    let read = |line| well_known_line(line).unwrap();
    assert_eq!(read("web:much.example 1000 200"), ("web:much.example".to_string(), (1.0, 1.0)));
    assert_eq!(read("flathub:org.Example 0 200"), ("flathub:org.example".to_string(), (0.0, 1.0)));
    assert_eq!(read("web:unknown.example 1000 0").1, (1.0, 0.0));
    let least = read("web:last.example 1000000 0").1 .0;
    assert!((least - 0.4).abs() < 0.001, "{least}");
    assert_eq!(well_known_line("no numbers"), None);
    assert_eq!(well_known_line("web:no.example many 3"), None);
}

/// Before any store has been asked, what everyone has heard of is still put forward.
#[test]
fn a_well_known_app_is_not_missing_from_a_first_start() {
    let charts = Charts::bundled();
    let score = |id: &str| charts.of(&AppId::parse(id).unwrap()).score;
    for id in ["winget:Mozilla.Firefox", "flathub:org.videolan.VLC", "brew:libreoffice", "winget:Valve.Steam"] {
        assert!(score(id) > 0.2 && score(id) < score("web:youtube.com"), "{id}: {}", score(id));
    }
}

/// A website or an app added to a list is not in the bundled numbers until they are made
/// again (`scripts/well-known.py`). What was looked up and not found has a line of noughts.
#[test]
fn all_that_the_lists_name_has_been_looked_up() {
    let looked_up = |id: &String| well_known().contains_key(&id.to_ascii_lowercase());
    let apps = crate::essentials::all().iter().filter(|app| !app.ids.iter().any(looked_up));
    let sites = crate::source::web::sites().iter().filter(|site| !looked_up(&format!("web:{}", site.host)));
    let without: Vec<&str> = apps.map(|app| app.name.as_str()).chain(sites.map(|site| site.name.as_str())).collect();
    assert!(without.is_empty(), "{without:?}");
}

/// Few Mac users install Steam: that is no reason to put it lower than before Homebrew was
/// asked.
#[test]
fn a_small_number_is_never_worse_than_none() {
    let few = Cask { name: "steam".to_string(), month: 1, quarter: 3 };
    let many = (0..20).map(|n| Cask { name: format!("other-{n}"), month: 90_000, quarter: 270_000 });
    let homebrew: Vec<Cask> = many.chain([few]).collect();
    let steam = |charts: Charts| charts.of(&AppId::parse("brew:steam").unwrap()).score;
    let asked = steam(Charts::from_kept(Kept { homebrew, ..Kept::default() }));
    assert!(asked > 0.5 && asked >= steam(Charts::bundled()), "{asked}");
}

/// The service is one, whichever of the two lists it is asked of.
#[test]
fn an_app_has_the_number_of_its_website_in_the_other_list() {
    let charts = Charts::bundled();
    for (app, host) in [("winget:Microsoft.OneDrive", "onedrive.live.com"), ("winget:Figma.Figma", "figma.com")] {
        let (app, site) = (charts.of(&AppId::parse(app).unwrap()), charts.of_site(host));
        assert!(app == site && site.score > 0.6, "{host}: {app:?} {site:?}");
    }
}

#[test]
fn a_store_is_asked_once_a_day_or_week_and_its_last_word_is_kept() {
    let dir = Folder::new();
    let stores = Stores::default();
    let asked = || stores.asked.swap(0, Ordering::SeqCst);
    let load = |language: &str, ask: Ask, now: u64| Charts::load(&stores, &dir.0, language, ask, now);
    let first = load("en", BOTH, NOW);
    assert_eq!(asked(), 3, "Flathub's list, and Homebrew's two");
    assert_eq!((load("en", BOTH, NOW + DAY - 1), asked()), (first.clone(), 0));
    assert_eq!((Charts::last_kept(&dir.0), asked()), (first.clone(), 0), "and shown at the next start at once");
    load("en", BOTH, NOW + DAY);
    assert_eq!(asked(), 1, "Flathub's again after a day");
    load("de", BOTH, NOW + DAY);
    assert_eq!(asked(), 1, "or in another language");
    load("de", BOTH, NOW + 7 * DAY);
    assert_eq!(asked(), 3, "both after a week");
    load("de", BOTH, NOW - 1);
    assert_eq!(asked(), 3, "or where the clock was put back");
    // No answer: what was last said stands.
    stores.down.store(true, Ordering::SeqCst);
    let later = load("de", BOTH, NOW + 30 * DAY);
    assert_eq!(later.flathub().len(), first.flathub().len());
    assert_eq!(later.homebrew, first.homebrew);
    // One the person switched off is neither asked nor counted.
    asked();
    let without = load("de", Ask { flathub: false, homebrew: false }, NOW + 30 * DAY);
    assert_eq!((asked(), without), (0, Charts { kept: without_stores(&later), ..Charts::default() }));
    // A file nobody can read is a first start, not a failure.
    std::fs::write(dir.0.join("charts.json"), "{ broken").unwrap();
    assert!(load("en", BOTH, NOW).of_site("youtube.com").score > 0.7);
}

fn without_stores(charts: &Charts) -> Kept {
    Kept { flathub: Vec::new(), homebrew: Vec::new(), ..charts.kept.clone() }
}

#[test]
fn what_flathub_says_of_an_app_is_enough_to_show_it() {
    let charts = told();
    let app = charts.flathub().iter().find(|app| app.name == "Unheard Of").unwrap();
    let shown = app.summary(Some("x86_64")).unwrap();
    assert_eq!(shown.id.to_string(), "flathub:org.example.Unheard");
    assert_eq!((shown.popularity, shown.categories.as_slice()), (Some(50_000), ["video"].as_slice()));
    assert!(shown.suits_tv());
    assert_eq!(app.summary(Some("aarch64")), None, "not built for that processor");
    let foul = Charted { id: "../etc".to_string(), ..app.clone() };
    assert_eq!(foul.summary(None), None);
}

#[test]
fn what_is_rising_is_told_by_two_of_homebrews_counts() {
    let charts = told();
    let rise = |id: &str| charts.rise_of(&AppId::parse(id).unwrap());
    assert_eq!(rise("flathub:md.obsidian.Obsidian"), Some(2.0), "by any of its ids, beside the usual app");
    assert_eq!(rise("brew:vlc"), Some(1.0));
    assert_eq!(rise("brew:firefox"), None, "not among its numbers");
}
