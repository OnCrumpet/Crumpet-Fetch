use super::*;
use crate::index::Index;
use crate::model::Rating;
use crate::platform::Platform;
use std::sync::Arc;

/// A folder of a test's own, gone when the test is over.
struct Folder(std::path::PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let dir = std::env::temp_dir().join(format!("crumpet-picks-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        Folder(dir)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn catalog(tv: bool) -> Catalog {
    let mut platform = Platform::preset("linux-x64-debian").unwrap();
    if tv {
        platform.form_factor = FormFactor::Tv;
    }
    Catalog::new(platform, Arc::new(crate::demo::DemoHttp), Index::default())
}

fn app(id: &str, name: &str, kind: &'static str, summary: &str) -> AppSummary {
    let mut app = AppSummary::new(AppId::parse(id).unwrap(), name);
    app.categories = vec![kind];
    app.summary = summary.to_string();
    app.popularity = Some(5_000);
    app
}

fn rated(mut app: AppSummary, stars: f32, count: u32) -> AppSummary {
    app.rating = Some(Rating { stars, count, spread: [0; 5] });
    app
}

fn section(title: &str, apps: Vec<AppSummary>) -> Section {
    Section { title: title.to_string(), apps }
}

fn lists() -> Vec<Section> {
    vec![
        section("Trending on Flathub", vec![app("flathub:org.example.Riser", "Riser", "utilities", "Bakes bread.")]),
        section(
            "New and updated on Flathub",
            vec![
                app("flathub:org.example.Unrated", "Unrated", "files", "Moves files."),
                rated(app("flathub:org.example.Fresh", "Fresh", "files", "Copies files."), 4.4, 40),
            ],
        ),
        section(
            "Popular on Flathub",
            vec![
                rated(app("flathub:org.example.Loved", "Loved", "science", "Maps the stars."), 4.8, 20),
                rated(app("steam:570", "Sold in millions", "games", "A game."), 4.9, 90_000),
                rated(app("flathub:org.example.Hardly", "Hardly", "science", "Counts to ten."), 5.0, 2),
            ],
        ),
    ]
}

fn have(all: &[(&str, &str)]) -> Vec<(AppId, String)> {
    all.iter().map(|(id, name)| (AppId::parse(id).unwrap(), name.to_string())).collect()
}

fn said(picks: &[Pick]) -> Vec<(&str, &Why)> {
    picks.iter().map(|pick| (pick.app.name.as_str(), &pick.why)).collect()
}

#[test]
fn each_place_has_its_own_rule_and_says_which() {
    let (catalog, dir) = (catalog(false), Folder::new("rules"));
    let (rows, lists) = (catalog.featured(), lists());
    let have = have(&[("flathub:org.gimp.GIMP", "GIMP")]);
    let from = From { rows: &rows, lists: &lists, all_in: true, have: &have, day: 20_000, how_many: 5 };
    let picks = catalog.picks_of_the_day(Some(&dir.0), from);
    let whys: Vec<&Why> = picks.iter().map(|pick| &pick.why).collect();
    let rising = Why::Rising("Flathub".to_string());
    let gimp = Why::Because("GIMP".to_string());
    assert_eq!(whys, [&Why::Popular, &rising, &gimp, &Why::Updated, &Why::Gem], "{:?}", said(&picks));
    assert_eq!(picks[1].app.name, "Riser");
    assert_ne!(picks[2].app.name, "GIMP");
    assert_eq!((picks[3].app.name.as_str(), picks[4].app.name.as_str()), ("Fresh", "Loved"));
    // At most two of a kind, and each app once.
    for pick in &picks {
        assert!(picks.iter().filter(|other| kind(&other.app) == kind(&pick.app)).count() <= 2);
        assert_eq!(picks.iter().filter(|other| other.app.id == pick.app.id).count(), 1);
    }
    // With nothing for the other rules, all are among the most used.
    let bare = From { lists: &[], have: &[], day: 20_100, ..from };
    let picks = catalog.picks_of_the_day(Some(&dir.0), bare);
    assert!(picks.len() == 5 && picks.iter().all(|pick| pick.why == Why::Popular), "{:?}", said(&picks));
}

#[test]
fn the_days_picks_stay_and_do_not_come_back_for_two_weeks() {
    let dir = Folder::new("days");
    let rows = catalog(false).featured();
    let lists = lists();
    let from = |day: u64| From { rows: &rows, lists: &lists, all_in: true, have: &[], day, how_many: 5 };
    let ids = |picks: &[Pick]| -> Vec<String> { picks.iter().map(|pick| pick.app.id.to_string()).collect() };
    let mut seen: Vec<(u64, String)> = Vec::new();
    for day in 0..6 {
        // (A catalog of its own each time, as after a start: the file is what is remembered.)
        let first = catalog(false).picks_of_the_day(Some(&dir.0), from(day));
        let again = catalog(false).picks_of_the_day(Some(&dir.0), From { lists: &[], ..from(day) });
        assert_eq!(ids(&first), ids(&again), "the same all day, whatever has come since");
        assert_eq!(first[0].why, again[0].why);
        for id in ids(&first) {
            assert!(!seen.iter().any(|(_, old)| *old == id), "day {day}: {id} again");
            seen.push((day, id));
        }
    }
    // A day with a clock put back has picks, too.
    assert_eq!(catalog(false).picks_of_the_day(Some(&dir.0), from(2)).len(), 5);
}

/// Found with real numbers on an Android TV: after ten days it had been shown everything
/// it has, and its picks were gone.
#[test]
fn a_device_with_little_to_choose_from_never_runs_out() {
    let (tv, dir) = (catalog(true), Folder::new("little"));
    let few = ["youtube.com", "netflix.com", "twitch.tv", "spotify.com", "lichess.org", "poki.com", "hulu.com"];
    let sites = few.map(crate::source::web::summary_of);
    let rows = [section("Most popular", sites.to_vec())];
    let from = |day: u64| From { rows: &rows, lists: &[], all_in: true, have: &[], day, how_many: 5 };
    let mut before: Vec<Pick> = Vec::new();
    for day in 0..40 {
        let picks = tv.picks_of_the_day(Some(&dir.0), from(day));
        assert_eq!(picks.len(), 5, "day {day}: {:?}", said(&picks));
        // The two that yesterday left out are there today.
        let rested = few.iter().filter(|host| !before.iter().any(|pick| pick.app.id.key == **host));
        assert!(before.is_empty() || rested.clone().all(|host| picks.iter().any(|pick| pick.app.id.key == *host)));
        before = picks;
    }
}

#[test]
fn what_was_installed_since_makes_room_and_is_not_shown_again() {
    let (catalog, dir) = (catalog(false), Folder::new("installed"));
    let (rows, lists) = (catalog.featured(), lists());
    let from = From { rows: &rows, lists: &lists, all_in: true, have: &[], day: 9, how_many: 5 };
    let first = catalog.picks_of_the_day(Some(&dir.0), from);
    let now_here = [(first[0].app.id.clone(), first[0].app.name.clone())];
    let next = catalog.picks_of_the_day(Some(&dir.0), From { have: &now_here, ..from });
    assert_eq!(next.len(), 5);
    assert!(!next.iter().any(|pick| pick.app.id == first[0].app.id));
    let stays = |old: &Pick| next.iter().any(|pick| pick.app.id == old.app.id && pick.why == old.why);
    assert!(first[1..].iter().all(stays), "the others stay");
    // By another of its ids, too: VLC from the snap is VLC.
    let snap = have(&[("snap:vlc", "vlc media player")]);
    let here = Here::new(&snap);
    assert!(here.has(&app("flathub:org.videolan.VLC", "VLC", "video", "")));
    assert!(!here.has(&app("flathub:io.mpv.Mpv", "mpv", "video", "")));
}

#[test]
fn until_the_lists_have_come_yesterdays_stand() {
    let (catalog, dir) = (catalog(false), Folder::new("waiting"));
    let (rows, lists) = (catalog.featured(), lists());
    let from = From { rows: &rows, lists: &lists, all_in: true, have: &[], day: 9, how_many: 5 };
    // A first start: what can be chosen so far, and nothing settled by it.
    let early = catalog.picks_of_the_day(Some(&dir.0), From { all_in: false, lists: &[], ..from });
    assert!(early.len() == 5 && !dir.0.join(KEPT_AS).exists());
    let settled = catalog.picks_of_the_day(Some(&dir.0), from);
    assert!(settled.iter().any(|pick| pick.why == Why::Rising("Flathub".to_string())));
    let morning = From { all_in: false, lists: &[], day: 10, ..from };
    assert_eq!(
        catalog.picks_of_the_day(Some(&dir.0), morning).iter().map(|pick| &pick.app.id).collect::<Vec<_>>(),
        settled.iter().map(|pick| &pick.app.id).collect::<Vec<_>>()
    );
    assert_ne!(catalog.picks_of_the_day(Some(&dir.0), From { day: 10, ..from })[0].app.id, settled[0].app.id);
}

#[test]
fn nothing_is_picked_that_does_not_suit_the_device_or_whoever_uses_it() {
    let dir = Folder::new("fit");
    let mut tv = catalog(true);
    let rows = tv.featured();
    let mut adult = app("flathub:org.example.Adult", "Adult", "games", "");
    (adult.adult, adult.game_kind) = (true, Some("horror"));
    let mut old = app("flathub:org.example.Eighteen", "Eighteen", "games", "");
    (old.min_age, old.game_kind) = (Some(18), Some("horror"));
    let desk = app("flathub:org.example.Sheet", "Sheet", "office", "");
    let trending = [section("Trending on Flathub", vec![adult, desk, old])];
    let from = |day: u64| From { rows: &rows, lists: &trending, all_in: true, have: &[], day, how_many: 5 };
    let picks = tv.picks_of_the_day(Some(&dir.0), from(1));
    assert!(!picks.is_empty() && picks.iter().all(|pick| pick.app.suits_tv()));
    assert!(picks.iter().any(|pick| pick.app.name == "Eighteen"));
    // (And read back from the file it is still fit for a TV: a pick would else be gone at the
    // next look.)
    assert!(picks.iter().all(|pick| tv.may_be_picked(&KeptPick::of(pick).pick().unwrap().app)));
    assert!(!picks.iter().any(|pick| matches!(pick.app.name.as_str(), "Adult" | "Sheet")));
    // Nor, on a TV, what Flathub files with what is watched and played and is neither, by
    // what it says of it. [Its own words for these on 2026-12-28.]
    let filed = |id: &str, names: &[&str]| {
        let mut app = AppSummary::new(AppId::parse(id).unwrap(), "One");
        crate::categories::map::file_freedesktop(&mut app, names);
        assert!(app.suits_tv(), "{id}");
        tv.may_be_picked(&app)
    };
    assert!(!filed("flathub:io.github.gnostiko.ready2rip", &["audiovideo", "audio"]));
    assert!(!filed("flathub:io.github.wivrn.wivrn", &["game", "network"]));
    assert!(filed("flathub:com.github.k4zmu2a.spacecadetpinball", &["game", "arcadegame"]));
    assert!(filed("flathub:org.videolan.VLC", &["audiovideo", "player", "recorder"]));
    // Family mode goes for what was already picked today, too.
    tv.set_parental(crate::parental::Policy { family_mode: true, up_to_age: Some(12), ..Default::default() });
    assert!(!tv.picks_of_the_day(Some(&dir.0), from(1)).iter().any(|pick| pick.app.name == "Eighteen"));
    // And a source switched off.
    let mut without = catalog(false);
    without.disabled = vec![SourceKind::Web];
    let rows = catalog(false).featured();
    let from = From { rows: &rows, lists: &[], all_in: true, have: &[], day: 40, how_many: 5 };
    assert!(without.picks_of_the_day(Some(&dir.0), from).iter().all(|pick| pick.app.id.source != SourceKind::Web));
    // Nor what saves videos from other people's sites.
    for (name, summary) in [("ytDownloader", "Get files."), ("Parabolic", "Download web video and audio.")] {
        assert!(!catalog(false).may_be_picked(&app("flathub:org.example.Saver", name, "video", summary)), "{name}");
    }
    assert!(catalog(false).may_be_picked(&app("flathub:org.example.Player", "Player", "video", "Plays videos.")));
    // No mailbox and no search engine.
    let mail = app("web:mail.google.com", "Gmail", "utilities", "");
    assert!(!without.may_be_picked(&mail) && !catalog(false).may_be_picked(&mail));
}

/// The reason stands on the home page, where anybody in the room reads it.
#[test]
fn something_for_adults_on_the_device_is_not_named_as_a_reason() {
    let (catalog, dir) = (catalog(false), Folder::new("because"));
    let one = |adult: bool| {
        let mut one = app("flathub:org.example.Mine", "Mine", "games", "Dig tunnels underground with friends");
        one.adult = adult;
        one
    };
    let other = app("flathub:org.example.Mole", "Mole", "games", "Dig tunnels underground alone");
    let have = have(&[("flathub:org.example.Mine", "Mine")]);
    let because = |adult: bool| {
        let lists = [section("New on Flathub", vec![one(adult), other.clone()])];
        let day = 50 + u64::from(adult) * 50;
        let from = From { rows: &[], lists: &lists, all_in: true, have: &have, day, how_many: 5 };
        let picks = catalog.picks_of_the_day(Some(&dir.0), from);
        picks.iter().any(|pick| pick.why == Why::Because("Mine".to_string()))
    };
    assert!(because(false));
    assert!(!because(true));
}

#[test]
fn the_more_used_come_up_the_more_often() {
    let apps = || {
        let name = |n: usize| app(&format!("flathub:org.example.App{n}"), &format!("App {n}"), "video", "");
        (0..20).map(|n| (if n == 0 { 10.0 } else { 1.0 }, name(n))).collect::<Vec<_>>()
    };
    let firsts: Vec<String> = (0..300).map(|day| drawn(day, apps())[0].name.clone()).collect();
    let times = |name: &str| firsts.iter().filter(|first| *first == name).count();
    assert!((60..150).contains(&times("App 0")), "{}", times("App 0"));
    assert!((1..20).all(|n| times(&format!("App {n}")) > 0), "and all of them now and then");
    assert_eq!(drawn(7, apps()), drawn(7, apps()));
}

/// A made-up catalog's apps have no numbers: it has picks all the same, says nothing of
/// why, and leaves no file.
#[test]
fn where_nobody_counts_there_are_picks_all_the_same() {
    let demo = Catalog::demo(Platform::preset("linux-x64-debian").unwrap());
    let rows = demo.featured();
    let from = From { rows: &rows, lists: &[], all_in: true, have: &[], day: 0, how_many: 5 };
    let picks = demo.picks_of_the_day(None, from);
    assert!(picks.len() == 5 && picks.iter().all(|pick| pick.why == Why::Any), "{:?}", said(&picks));
    assert_eq!(said(&demo.picks_of_the_day(None, from)), said(&picks));
}
