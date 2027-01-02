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
    let from = From {
        rows: &rows,
        lists: &lists,
        all_in: true,
        all_here: true,
        have: &have,
        taste: None,
        day: 20_000,
        how_many: 5,
    };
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
    let bare = From { lists: &[], have: &[], taste: None, day: 20_100, ..from };
    let picks = catalog.picks_of_the_day(Some(&dir.0), bare);
    assert!(picks.len() == 5 && picks.iter().all(|pick| pick.why == Why::Popular), "{:?}", said(&picks));
}

#[test]
fn the_days_picks_stay_and_do_not_come_back_for_two_weeks() {
    let dir = Folder::new("days");
    let rows = catalog(false).featured();
    let lists = lists();
    let from = |day: u64| From {
        rows: &rows,
        lists: &lists,
        all_in: true,
        all_here: true,
        have: &[],
        taste: None,
        day,
        how_many: 5,
    };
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
    let from = |day: u64| From {
        rows: &rows,
        lists: &[],
        all_in: true,
        all_here: true,
        have: &[],
        taste: None,
        day,
        how_many: 5,
    };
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
    let from =
        From { rows: &rows, lists: &lists, all_in: true, all_here: true, have: &[], taste: None, day: 9, how_many: 5 };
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
    // And by a distribution's name for it: Debian's firefox-esr is Firefox.
    let debian = Here::new(&have(&[("apt:firefox-esr", "Firefox ESR")]));
    assert!(debian.has(&app("flathub:org.mozilla.firefox", "Firefox", "browsers", "")));
}

#[test]
fn until_the_lists_have_come_yesterdays_stand() {
    let (catalog, dir) = (catalog(false), Folder::new("waiting"));
    let (rows, lists) = (catalog.featured(), lists());
    let from =
        From { rows: &rows, lists: &lists, all_in: true, all_here: true, have: &[], taste: None, day: 9, how_many: 5 };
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
    let from = |day: u64| From {
        rows: &rows,
        lists: &trending,
        all_in: true,
        all_here: true,
        have: &[],
        taste: None,
        day,
        how_many: 5,
    };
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
    // (Kando, a menu to start things from at a desk, says that it takes a controller.)
    for (kind, fit) in [("utilities", false), ("games", true)] {
        let mut app = app("flathub:org.example.Pad", "Pad", kind, "Takes a controller.");
        app.controls.gamepad = true;
        assert!(app.suits_tv());
        assert_eq!(tv.may_be_picked(&app), fit, "{kind}");
    }
    // Family mode goes for what was already picked today, too.
    tv.set_parental(crate::parental::Policy { family_mode: true, up_to_age: Some(12), ..Default::default() });
    assert!(!tv.picks_of_the_day(Some(&dir.0), from(1)).iter().any(|pick| pick.app.name == "Eighteen"));
    // And a source switched off.
    let mut without = catalog(false);
    without.disabled = vec![SourceKind::Web];
    let rows = catalog(false).featured();
    let from =
        From { rows: &rows, lists: &[], all_in: true, all_here: true, have: &[], taste: None, day: 40, how_many: 5 };
    assert!(without.picks_of_the_day(Some(&dir.0), from).iter().all(|pick| pick.app.id.source != SourceKind::Web));
    // Nor what saves videos from other people's sites.
    for (name, summary) in [("ytDownloader", "Get files."), ("Parabolic", "Download web video and audio.")] {
        assert!(!catalog(false).may_be_picked(&app("flathub:org.example.Saver", name, "video", summary)), "{name}");
    }
    // Whatever language its store tells of it in.
    let german = app("flathub:org.nickvision.tubeconverter", "Parabolic", "video", "Videos aus dem Netz laden.");
    assert!(!catalog(false).may_be_picked(&german));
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
        let from =
            From { rows: &[], lists: &lists, all_in: true, all_here: true, have: &have, taste: None, day, how_many: 5 };
        let picks = catalog.picks_of_the_day(Some(&dir.0), from);
        picks.iter().any(|pick| pick.why == Why::Because("Mine".to_string()))
    };
    assert!(because(false));
    assert!(!because(true));
}

/// Flathub's lists tell no ages, so an app picked while Family mode was off may turn out to
/// be for adults, and what does the job of an app on the device is on no list at all.
#[test]
fn family_mode_holds_for_what_only_an_apps_own_page_tells() {
    let dir = Folder::new("ages");
    let family = |up_to_age: Option<u8>| {
        let mut catalog = catalog(false);
        catalog.set_parental(crate::parental::Policy { family_mode: true, up_to_age, ..Default::default() });
        catalog
    };
    let told = |catalog: &Catalog, id: &AppId, said: (bool, Option<u8>)| {
        catalog.ages.lock().unwrap().insert(id.clone(), (std::time::Instant::now(), Some(said)));
    };
    let lists = lists();
    let have = have(&[("flathub:org.gimp.GIMP", "GIMP")]);
    let from =
        From { rows: &[], lists: &lists, all_in: true, all_here: true, have: &have, taste: None, day: 1, how_many: 5 };
    let open = catalog(false).picks_of_the_day(Some(&dir.0), from);
    let riser = AppId::parse("flathub:org.example.Riser").unwrap();
    assert!(open.iter().any(|pick| pick.app.id == riser));
    assert!(open.iter().any(|pick| pick.why == Why::Because("GIMP".to_string())), "{:?}", said(&open));
    for age in [None, Some(12)] {
        // Nobody has been asked, or gave no answer: not put forward.
        let strict = family(age);
        assert!(strict
            .picks_of_the_day(Some(&dir.0), from)
            .iter()
            .all(|pick| pick.app.id.source != SourceKind::Flathub));
        // Its page says it is for adults, or for a child.
        told(&strict, &riser, (true, Some(18)));
        assert!(!strict.picks_of_the_day(Some(&dir.0), from).iter().any(|pick| pick.app.id == riser), "{age:?}");
        told(&strict, &riser, (false, Some(3)));
        assert!(strict.may_be_picked(&app("flathub:org.example.Riser", "Riser", "utilities", "")), "{age:?}");
    }
}

/// Steam is asked for ages only where Family mode goes by one: what was picked before that
/// has none, and is no longer a pick, though its list has said since that it is for adults.
#[test]
fn a_change_of_family_mode_chooses_anew() {
    let (mut catalog, dir) = (catalog(false), Folder::new("steam"));
    catalog.essentials = false;
    // (A website stands in for the game: this catalog has no Steam.)
    let game = |age: Option<u8>| {
        let mut game = app("web:bloody.example.org", "Bloody", "games", "A game.");
        game.min_age = age;
        [section("New on Steam", vec![game])]
    };
    let (unasked, asked) = (game(None), game(Some(18)));
    let from =
        From { rows: &[], lists: &unasked, all_in: true, all_here: true, have: &[], taste: None, day: 1, how_many: 5 };
    assert_eq!(catalog.picks_of_the_day(Some(&dir.0), from).len(), 1);
    catalog.set_parental(crate::parental::Policy { family_mode: true, up_to_age: Some(12), ..Default::default() });
    assert_eq!(catalog.picks_of_the_day(Some(&dir.0), From { lists: &asked, ..from }), []);
    // Nor does it stay for the day where the list that tells no age came first after that.
    let next = From { day: 40, ..from };
    assert_eq!(catalog.picks_of_the_day(Some(&dir.0), From { lists: &[], ..next }), []);
    assert_eq!(catalog.picks_of_the_day(Some(&dir.0), next).len(), 1);
    assert_eq!(catalog.picks_of_the_day(Some(&dir.0), From { lists: &asked, ..next }), []);
}

/// Two lists may tell of one app, and one of them know less of it (our own never say that an
/// app takes touch): it stays the day's pick all the same.
#[test]
fn a_list_that_knows_less_of_an_app_does_not_take_it_out() {
    let mut platform = Platform::preset("linux-x64-debian").unwrap();
    platform.form_factor = FormFactor::Mobile;
    let (catalog, dir) =
        (Catalog::new(platform, Arc::new(crate::demo::DemoHttp), Index::default()), Folder::new("knows-less"));
    let less = app("flathub:org.example.Riser", "Riser", "utilities", "Bakes bread.");
    let mut more = less.clone();
    more.controls.touch = true;
    let (rows, lists) = ([section("Utilities", vec![less])], [section("Trending on Flathub", vec![more])]);
    let from =
        From { rows: &rows, lists: &lists, all_in: true, all_here: true, have: &[], taste: None, day: 1, how_many: 5 };
    for look in 1..=3 {
        assert_eq!(catalog.picks_of_the_day(Some(&dir.0), from).len(), 1, "look {look}");
    }
}

/// What does the job of an app on the device and is on no list has been asked its age by
/// nobody: not put forward in Family mode.
#[test]
fn in_family_mode_nothing_off_the_lists_stands_in_for_an_app() {
    let platform = Platform::preset("macos-arm64").unwrap();
    let http = Arc::new(crate::demo::DemoHttp);
    let mut catalog = Catalog::new(platform.clone(), http.clone(), Index::default());
    catalog.sources.push(Arc::new(crate::source::homebrew::Homebrew::new(http, &platform)));
    let (have, dir) = (have(&[("brew:gimp", "GIMP")]), Folder::new("off-the-lists"));
    let from =
        From { rows: &[], lists: &[], all_in: true, all_here: true, have: &have, taste: None, day: 1, how_many: 5 };
    let because = |catalog: &Catalog| {
        let picks = catalog.picks_of_the_day(Some(&dir.0), from);
        picks.iter().filter(|pick| pick.why == Why::Because("GIMP".to_string())).count()
    };
    assert_eq!(because(&catalog), 1);
    catalog.set_parental(crate::parental::Policy { family_mode: true, up_to_age: Some(12), ..Default::default() });
    assert_eq!(because(&catalog), 0);
}

/// A Linux that runs Android apps is still put forward what is made for it: neither what does
/// the job of an app on it nor what a list has is an app of F-Droid's there. On a phone both are.
#[test]
fn on_a_linux_that_runs_android_apps_none_is_a_pick() {
    let mut teacake = Platform::preset("linux-x64-arch").unwrap();
    teacake.linux.as_mut().unwrap().android = true;
    let lists = [section("New on F-Droid", vec![app("fdroid:org.example.mines", "Mines", "games", "A game.")])];
    let have = have(&[("flathub:re.fossplant.songrec", "SongRec")]);
    for (platform, how_many) in [(teacake, 0), (Platform::preset("android-arm64").unwrap(), 2)] {
        let dir = Folder::new(&format!("teacake-{how_many}"));
        let mut catalog = Catalog::demo(platform);
        catalog.essentials = false;
        assert!(catalog.active_sources().contains(&SourceKind::FDroid));
        let from = From {
            rows: &[],
            lists: &lists,
            all_in: true,
            all_here: true,
            have: &have,
            taste: None,
            day: 1,
            how_many: 5,
        };
        let picks = catalog.picks_of_the_day(Some(&dir.0), from);
        let of_f_droid = picks.iter().filter(|pick| pick.app.id.source == SourceKind::FDroid).count();
        assert_eq!(of_f_droid, how_many, "{:?}", said(&picks));
    }
}

/// "Recommend the most used apps", switched off, holds for the picks at once.
#[test]
fn switched_off_nothing_is_picked_for_being_much_used() {
    let dir = Folder::new("off");
    let (mut catalog, lists) = (catalog(false), lists());
    let rows = catalog.featured();
    let from = |day: u64| From {
        rows: &rows,
        lists: &lists,
        all_in: true,
        all_here: true,
        have: &[],
        taste: None,
        day,
        how_many: 5,
    };
    let popular = |picks: &[Pick]| picks.iter().filter(|pick| pick.why == Why::Popular).count();
    let on = catalog.picks_of_the_day(Some(&dir.0), from(1));
    assert!(popular(&on) >= 2, "{:?}", said(&on));
    catalog.essentials = false;
    let rows = catalog.featured();
    let off = From { rows: &rows, ..from(1) };
    for day in [1, 2] {
        let picks = catalog.picks_of_the_day(Some(&dir.0), From { day, ..off });
        assert!(!picks.is_empty() && popular(&picks) == 0, "day {day}: {:?}", said(&picks));
    }
    // Nor do yesterday's stand in the morning, from when it was on. And on again, at once.
    catalog.essentials = true;
    let morning = catalog.picks_of_the_day(Some(&dir.0), From { all_in: false, ..from(3) });
    assert!(popular(&morning) >= 1);
    assert!(popular(&catalog.picks_of_the_day(Some(&dir.0), from(2))) >= 1);
}

#[test]
fn a_reason_goes_with_what_it_was_and_is_not_kept_on_record() {
    let (mut catalog, dir, lists) = (catalog(false), Folder::new("reason"), lists());
    let rows = catalog.featured();
    let gimp = have(&[("flathub:org.gimp.GIMP", "GIMP")]);
    let from = From {
        rows: &rows,
        lists: &lists,
        all_in: true,
        all_here: true,
        have: &gimp,
        taste: None,
        day: 1,
        how_many: 5,
    };
    let because = |picks: &[Pick]| picks.iter().any(|pick| matches!(pick.why, Why::Because(_)));
    assert!(because(&catalog.picks_of_the_day(Some(&dir.0), from)));
    // At a start the device has not been looked through yet: it stands till then.
    let start = From { have: &[], all_here: false, ..from };
    assert!(because(&catalog.picks_of_the_day(Some(&dir.0), start)));
    let removed = catalog.picks_of_the_day(Some(&dir.0), From { have: &[], ..from });
    assert!(!because(&removed) && removed.len() == 5, "{:?}", said(&removed));
    // Installed again, its pick is fit once more: still five.
    assert_eq!(catalog.picks_of_the_day(Some(&dir.0), from).len(), 5);
    // Another day's file names nothing the person had.
    let other = Folder::new("record");
    catalog.picks_kept = Default::default();
    assert!(because(&catalog.picks_of_the_day(Some(&other.0), from)));
    catalog.picks_of_the_day(Some(&other.0), From { have: &[], taste: None, day: 2, ..from });
    assert!(!std::fs::read_to_string(other.0.join(KEPT_AS)).unwrap().contains("GIMP"));
    // A store switched off is not named as the one that counts.
    let rising = |picks: &[Pick]| picks.iter().any(|pick| matches!(pick.why, Why::Rising(_)));
    catalog.picks_kept = Default::default();
    let third = Folder::new("store");
    let from = From { have: &[], ..from };
    assert!(rising(&catalog.picks_of_the_day(Some(&third.0), from)));
    catalog.disabled = vec![SourceKind::Flathub];
    assert!(!rising(&catalog.picks_of_the_day(Some(&third.0), From { lists: &[], ..from })));
}

/// Opened before the network is there, the day would be settled on one rule alone.
#[test]
fn a_day_chosen_without_any_list_is_chosen_again_when_they_come() {
    let (catalog, dir, lists) = (catalog(false), Folder::new("bare"), lists());
    let rows = catalog.featured();
    let from =
        From { rows: &rows, lists: &[], all_in: true, all_here: true, have: &[], taste: None, day: 1, how_many: 5 };
    let bare = catalog.picks_of_the_day(Some(&dir.0), from);
    assert!(bare.iter().all(|pick| pick.why == Why::Popular));
    assert_eq!(said(&catalog.picks_of_the_day(Some(&dir.0), from)), said(&bare));
    let full = catalog.picks_of_the_day(Some(&dir.0), From { lists: &lists, ..from });
    assert!(full.iter().any(|pick| pick.why == Why::Gem), "{:?}", said(&full));
    assert_eq!(full[0].app.id, bare[0].app.id, "the first is the same");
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
    let from =
        From { rows: &rows, lists: &[], all_in: true, all_here: true, have: &[], taste: None, day: 0, how_many: 5 };
    let picks = demo.picks_of_the_day(None, from);
    assert!(picks.len() == 5 && picks.iter().all(|pick| pick.why == Why::Any), "{:?}", said(&picks));
    assert_eq!(said(&demo.picks_of_the_day(None, from)), said(&picks));
}

/// Two racing games and a drawing app, beside the other lists.
fn races() -> Vec<Section> {
    let game = |id: &str, name: &str, kind: &'static str| {
        let mut game = app(id, name, "games", "");
        game.game_kind = Some(kind);
        rated(game, 4.5, 300)
    };
    let mut lists = lists();
    lists.push(section(
        "New on Steam",
        vec![
            game("flathub:org.example.Game101", "Dust Rally", "racing"),
            game("flathub:org.example.Game102", "Night Circuit", "racing"),
            game("flathub:org.example.Game103", "Blockfall", "puzzle"),
        ],
    ));
    lists
}

fn liking(id: &str, name: &str, kind: &'static str) -> crate::taste::Taste {
    let mut liked = app(id, name, "games", "");
    liked.game_kind = Some(kind);
    let mut taste = crate::taste::Taste::default();
    taste.like(&liked, 1);
    taste
}

const NOW: u64 = 20_000 * 24 * 60 * 60;

fn signs(taste: &crate::taste::Taste, on: bool) -> Signs {
    taste.signs(on, &crate::library::Library::default(), &[], NOW)
}

#[test]
fn what_the_person_liked_comes_first_with_its_reason() {
    let (catalog, dir, lists) = (catalog(false), Folder::new("liked"), races());
    let rows = catalog.featured();
    let taste = liking("flathub:org.example.Game100", "Hill Racer", "racing");
    let signs = signs(&taste, true);
    let from = From {
        rows: &rows,
        lists: &lists,
        all_in: true,
        all_here: true,
        have: &[],
        taste: Some(&signs),
        day: 20_000,
        how_many: 5,
    };
    let picks = catalog.picks_of_the_day(Some(&dir.0), from);
    assert_eq!(picks[0].why, Why::Liked("Hill Racer".to_string()), "{:?}", said(&picks));
    assert!(["Dust Rally", "Night Circuit"].contains(&picks[0].app.name.as_str()) && picks[0].strong);
    assert_eq!(picks.len(), 5);
    assert_eq!(picks.iter().filter(|pick| pick.why.is_personal()).count(), 1, "one reason makes one pick");
    assert!(picks[1..].iter().all(|pick| !pick.strong));

    // Kept over a restart, with the mark for the banner.
    let again = Catalog::new(catalog.platform.clone(), Arc::new(crate::demo::DemoHttp), Index::default());
    let kept = &again.picks_of_the_day(Some(&dir.0), from)[0];
    assert_eq!((&kept.app.id, &kept.why, kept.strong), (&picks[0].app.id, &picks[0].why, true));
}

#[test]
fn always_something_that_does_not_go_by_the_person() {
    let (catalog, lists) = (catalog(false), races());
    let rows = catalog.featured();
    let mut taste = liking("flathub:org.example.Game100", "Hill Racer", "racing");
    for (id, name) in [("flathub:org.gimp.GIMP", "GIMP"), ("flathub:org.videolan.VLC", "VLC")] {
        taste.like(&app(id, name, "graphics", ""), 1);
    }
    for (id, name) in [("flathub:org.mozilla.firefox", "Firefox"), ("flathub:org.libreoffice.LibreOffice", "Libre")] {
        taste.like(&app(id, name, "office", ""), 1);
    }
    let signs = signs(&taste, true);
    for day in 20_000..20_010 {
        let from = From {
            rows: &rows,
            lists: &lists,
            all_in: true,
            all_here: true,
            have: &[],
            taste: Some(&signs),
            day,
            how_many: 5,
        };
        let picks = catalog.picks_of_the_day(None, from);
        let personal = picks.iter().filter(|pick| pick.why.is_personal()).count();
        assert!((1..=3).contains(&personal) && picks.len() == 5, "{:?}", said(&picks));
    }
}

#[test]
fn what_is_hidden_or_of_a_kind_not_wanted_is_gone_at_once() {
    let (catalog, dir, lists) = (catalog(false), Folder::new("hidden"), races());
    let rows = catalog.featured();
    let mut taste = liking("flathub:org.example.Game100", "Hill Racer", "racing");
    let on = signs(&taste, true);
    let from = From {
        rows: &rows,
        lists: &lists,
        all_in: true,
        all_here: true,
        have: &[],
        taste: Some(&on),
        day: 20_000,
        how_many: 5,
    };
    let first = catalog.picks_of_the_day(Some(&dir.0), from)[0].app.clone();
    taste.hide(&first, 2);
    let hidden = signs(&taste, true);
    let picks = catalog.picks_of_the_day(Some(&dir.0), From { taste: Some(&hidden), ..from });
    assert!(picks.len() == 5 && picks.iter().all(|pick| pick.app.id != first.id), "{:?}", said(&picks));
    // Hidden stays hidden with the rest switched off.
    let off = signs(&taste, false);
    for day in 20_001..20_030 {
        let picks = catalog.picks_of_the_day(None, From { taste: Some(&off), day, ..from });
        assert!(picks.iter().all(|pick| pick.app.id != first.id));
    }
    taste.lean("games", crate::taste::Leaning::Never);
    let never = signs(&taste, true);
    let picks = catalog.picks_of_the_day(Some(&dir.0), From { taste: Some(&never), ..from });
    assert!(picks.iter().all(|pick| kind(&pick.app) != "games"), "{:?}", said(&picks));
}

#[test]
fn switched_off_or_forgotten_no_reason_of_the_persons_is_left_in_the_file() {
    let (catalog, dir, lists) = (catalog(false), Folder::new("swept"), races());
    let rows = catalog.featured();
    let taste = liking("flathub:org.example.Game100", "Hill Racer", "racing");
    let (on, off) = (signs(&taste, true), signs(&taste, false));
    let forgotten = signs(&crate::taste::Taste::default(), true);
    let have = have(&[("flathub:org.gimp.GIMP", "GIMP")]);
    let from = From {
        rows: &rows,
        lists: &lists,
        all_in: true,
        all_here: true,
        have: &have,
        taste: Some(&on),
        day: 20_000,
        how_many: 5,
    };
    let kept = || std::fs::read_to_string(dir.0.join(KEPT_AS)).unwrap();
    for (then, all_in) in [(&off, true), (&off, false), (&forgotten, true), (&forgotten, false)] {
        catalog.picks_of_the_day(Some(&dir.0), from);
        assert!(kept().contains("Hill Racer"));
        let picks = catalog.picks_of_the_day(Some(&dir.0), From { taste: Some(then), all_in, ..from });
        assert!(picks.iter().all(|pick| !pick.why.is_personal() && !pick.strong), "{:?}", said(&picks));
        assert!(!kept().contains("Hill Racer"), "{}", kept());
        // (Chosen anew for the next round.)
        catalog.picks_kept.lock().unwrap().take();
        let _ = std::fs::remove_dir_all(&dir.0);
    }
}

#[test]
fn deleting_takes_the_reasons_out_of_the_file_or_says_it_could_not() {
    let (catalog, dir, lists) = (catalog(false), Folder::new("why-deleted"), races());
    let rows = catalog.featured();
    let on = signs(&liking("flathub:org.example.Game100", "Hill Racer", "racing"), true);
    let from = From {
        rows: &rows,
        lists: &lists,
        all_in: true,
        all_here: true,
        have: &[],
        taste: Some(&on),
        day: 20_000,
        how_many: 5,
    };
    catalog.picks_of_the_day(Some(&dir.0), from);
    let file = dir.0.join(KEPT_AS);
    let kept = || std::fs::read_to_string(&file).unwrap();
    assert!(kept().contains("Hill Racer"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o077, 0, "nobody else may read it");
    }
    // Something in the way of writing it is said, and the next try mends it.
    let before = kept();
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir(&file).unwrap();
    assert!(catalog.forget_why_picked(Some(&dir.0)).is_err());
    std::fs::remove_dir(&file).unwrap();
    std::fs::write(&file, before).unwrap();
    let half = dir.0.join("picks.json.1234.tmp");
    std::fs::write(&half, kept()).unwrap();
    catalog.forget_why_picked(Some(&dir.0)).unwrap();
    assert!(!half.exists());
    assert!(!kept().contains("Hill Racer") && !kept().contains("liked"), "{}", kept());
}
