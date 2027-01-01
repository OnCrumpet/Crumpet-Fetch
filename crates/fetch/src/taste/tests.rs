use super::*;
use crate::library::{Favourite, InstalledApp};

const NOW: u64 = 1_800_000_000;

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let dir = std::env::temp_dir().join(format!("crumpet-taste-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Folder(dir)
    }

    fn library(&self) -> PathBuf {
        self.0.join("library.json")
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn game(id: &str, kind: &'static str) -> AppSummary {
    let mut app = AppSummary::new(AppId::parse(id).unwrap(), id);
    app.categories = vec!["games"];
    app.game_kind = Some(kind);
    app
}

fn installed(id: &str, played: u64) -> InstalledApp {
    serde_json::from_value(serde_json::json!({ "id": id, "name": id, "version": "1", "played": played })).unwrap()
}

#[test]
fn liked_and_hidden_are_one_or_the_other_and_each_is_forgotten_by_itself() {
    let mut taste = Taste::default();
    let racer = game("steam:1", "racing");
    taste.like(&racer, NOW);
    taste.like(&racer, NOW);
    assert!(taste.likes(&racer.id) && taste.liked.len() == 1);
    taste.hide(&racer, NOW);
    assert!(taste.hides(&racer.id) && !taste.likes(&racer.id));
    taste.opened(&racer, NOW);
    taste.removed(&racer, NOW - 60, NOW);
    // Neither that its page was opened nor that it was removed is what the person said of it.
    taste.forget_page("steam:1");
    assert!(taste.looked.is_empty() && taste.left.len() == 1 && taste.hides(&racer.id));
    taste.forget_removal("steam:1");
    assert!(taste.left.is_empty() && taste.hides(&racer.id));
    taste.take_back("steam:1");
    assert_eq!(taste, Taste::default());
}

#[test]
fn nothing_for_adults_and_no_torrent_is_remembered() {
    let mut taste = Taste::default();
    let adult = AppSummary { adult: true, ..game("steam:1", "racing") };
    let restricted = AppSummary { restricted: true, ..game("steam:2", "racing") };
    let torrent = AppSummary { id: AppId::new(SourceKind::Torrent, "ab"), ..game("steam:3", "racing") };
    for app in [&adult, &restricted, &torrent] {
        taste.like(app, NOW);
        taste.hide(app, NOW);
        taste.opened(app, NOW);
        taste.removed(app, NOW - 60, NOW);
    }
    assert_eq!(taste, Taste::default());
}

#[test]
fn nothing_is_on_before_the_person_says_so_nor_in_family_mode() {
    let mut taste = Taste::default();
    assert!(!taste.is_on(false, false) && taste.is_on(false, true));
    taste.on = Some(true);
    assert!(taste.is_on(false, false) && !taste.is_on(true, false));
    taste.paused = true;
    assert!(!taste.is_on(false, true));
}

#[test]
fn a_look_fades_and_goes() {
    let mut taste = Taste::default();
    let farm = game("steam:5", "simulation");
    let weight = |taste: &Taste, now| {
        let signs = taste.signs(true, &Library::default(), &[], now);
        signs.all.first().map(|told| signs.weight(told, &told.kind))
    };
    taste.opened(&farm, NOW);
    assert_eq!(weight(&taste, NOW), None, "one look says nothing");
    taste.opened(&farm, NOW);
    assert_eq!(weight(&taste, NOW), Some(1.0));
    let month = weight(&taste, NOW + 30 * DAY).unwrap();
    assert!((month - 0.5).abs() < 0.001, "{month}");
    assert_eq!(weight(&taste, NOW + 181 * DAY), None);
    taste.opened(&game("steam:6", "racing"), NOW + 181 * DAY);
    assert_eq!(taste.looked.len(), 1, "gone from the file too");
}

#[test]
fn the_library_speaks_for_itself_and_what_leaves_it_stops() {
    let mut library = Library { library: vec![installed("steam:1", 0), installed("steam:2", 0)], ..Library::default() };
    library.favourites.push(Favourite::of(&game("steam:3", "puzzle")));
    library.favourites.push(Favourite { brought: true, ..Favourite::of(&game("steam:4", "puzzle")) });
    library.library.push(InstalledApp { adult: true, ..installed("steam:9", 900_000) });
    let taste = Taste::default();
    let played = [(AppId::parse("steam:2").unwrap(), 31 * 3_600)];
    let signs = taste.signs(true, &library, &played, NOW);
    let whys: Vec<_> = signs.all.iter().map(|told| (told.id.to_string(), told.why, is_strong(told.weight))).collect();
    assert_eq!(
        whys,
        [
            ("steam:1".to_string(), Sign::Has, false),
            ("steam:2".to_string(), Sign::Played, true),
            ("steam:3".to_string(), Sign::Wanted, false),
        ]
    );
    library.library.clear();
    assert_eq!(taste.signs(true, &library, &played, NOW).all.len(), 1);
    assert!(taste.signs(false, &library, &played, NOW).all.is_empty());
}

#[test]
fn what_is_said_of_a_kind_counts_for_all_games_unless_one_is_named() {
    let mut taste = Taste::default();
    taste.like(&game("steam:1", "racing"), NOW);
    let of = |taste: &Taste| {
        let signs = taste.signs(true, &Library::default(), &[], NOW);
        signs.weight(&signs.all[0], "games/racing")
    };
    assert_eq!(of(&taste), 5.0);
    taste.lean("games", Leaning::Never);
    assert_eq!(of(&taste), 0.0);
    taste.lean("games/racing", Leaning::More);
    assert_eq!(of(&taste), 9.0);
    taste.lean("games/racing", Leaning::Normal);
    taste.lean("games", Leaning::Normal);
    taste.hide(&game("steam:2", "racing"), NOW);
    taste.removed(&game("steam:3", "racing"), NOW - 60, NOW);
    taste.removed(&game("steam:4", "racing"), NOW - 2 * DAY, NOW);
    assert_eq!(of(&taste), 4.0, "one hidden and one removed at once, not one kept for two days");
}

#[test]
fn another_apps_changes_and_what_it_does_not_know_are_kept() {
    let folder = Folder::new("shared");
    let library = folder.library();
    Taste::change(&library, |taste| taste.like(&game("steam:1", "racing"), NOW)).unwrap();
    let text = std::fs::read_to_string(Taste::file(&library)).unwrap();
    std::fs::write(Taste::file(&library), text.replacen('{', "{\"films\": [\"x\"],", 1)).unwrap();
    Taste::change(&library, |taste| taste.like(&game("steam:2", "racing"), NOW)).unwrap();
    let text = std::fs::read_to_string(Taste::file(&library)).unwrap();
    assert!(text.contains("films") && text.contains("steam:1") && text.contains("steam:2"), "{text}");
    Taste::delete_all(&library).unwrap();
    let text = std::fs::read_to_string(Taste::file(&library)).unwrap();
    assert!(!text.contains("films") && !text.contains("steam:"), "{text}");
}

#[test]
fn a_damaged_file_is_off_and_deleting_takes_its_copies_too() {
    let folder = Folder::new("damaged");
    let library = folder.library();
    std::fs::write(Taste::file(&library), "{\"on\": true, \"liked\": [\"Hill").unwrap();
    assert_eq!(Taste::read(&library).on, Some(false));
    assert!(Taste::anything_kept(&library), "what it held is still there");
    Taste::change(&library, |taste| taste.on = Some(true)).unwrap();
    assert_eq!(Taste::read(&library).on, Some(true));
    let copies = || {
        let all = std::fs::read_dir(&folder.0).unwrap().flatten();
        all.filter(|entry| entry.file_name().to_string_lossy().contains(".corrupt-")).count()
    };
    assert_eq!(copies(), 1);
    assert!(Taste::anything_kept(&library), "the copy");
    // (As a write that was cut short leaves it.)
    let half = Taste::file(&library).with_file_name("taste.json.1234.tmp");
    std::fs::write(&half, "{}").unwrap();
    Taste::delete_all(&library).unwrap();
    assert_eq!((copies(), half.exists(), Taste::read(&library).on), (0, false, Some(true)));
    assert!(!Taste::anything_kept(&library), "only the yes");
}

#[cfg(unix)]
#[test]
fn only_the_person_can_read_it() {
    use std::os::unix::fs::PermissionsExt;
    let folder = Folder::new("private");
    Taste::change(&folder.library(), |taste| taste.on = Some(true)).unwrap();
    let mode = std::fs::metadata(Taste::file(&folder.library())).unwrap().permissions().mode();
    assert_eq!(mode & 0o077, 0);
}

/// None of it may be put into a request. What asks the network for anything is elsewhere in
/// this crate, so nothing but the day's picks, which ask for nothing, may know of it.
#[test]
fn nothing_that_asks_the_network_knows_of_it() {
    fn look(folder: &Path, knows: &mut Vec<String>) {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                look(&path, knows);
            } else if path.extension().is_some_and(|ending| ending == "rs") && !path.ends_with("tests.rs") {
                let text = std::fs::read_to_string(&path).unwrap();
                if ["taste::", "taste.json", "::taste", "mod taste"].iter().any(|word| text.contains(word)) {
                    knows.push(
                        path.iter().rev().take(3).map(|part| part.to_string_lossy()).collect::<Vec<_>>().join(" < "),
                    );
                }
            }
        }
    }
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut knows = Vec::new();
    look(crates, &mut knows);
    knows.sort();
    assert_eq!(knows, ["lib.rs < src < fetch", "picks.rs < src < fetch", "taste.rs < src < fetch"]);
}
