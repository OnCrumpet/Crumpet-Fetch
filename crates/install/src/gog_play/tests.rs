use super::saves::{game_through_proton, Saves};
use super::*;
use crate::gog_saves::Keep;
use crumpet_fetch::demo::DemoHttp;
use crumpet_fetch_accounts::gog_played::{self, Session};
use crumpet_fetch_accounts::secrets::{FileVault, GOG};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

const ME: &str = "48628349957132247";
/// Starfall Tactics, the demonstration's game with saves in GOG's cloud.
const GAME: u64 = 1207658924;

/// The demonstration's GOG, which also takes the times games were played.
struct Gog {
    demo: DemoHttp,
    told: Mutex<Vec<String>>,
    away: AtomicBool,
}

impl Http for Gog {
    fn get(&self, url: &str) -> Result<String> {
        self.demo.get(url)
    }
    fn get_private(&self, url: &str) -> Result<String> {
        self.demo.get_private(url)
    }
    fn get_signed(&self, url: &str, authorization: &str) -> Result<String> {
        self.demo.get_signed(url, authorization)
    }
    fn get_signed_bytes(
        &self,
        url: &str,
        authorization: &str,
        wanted: &[&str],
        most: u64,
    ) -> Result<crumpet_fetch::http::Fetched> {
        self.demo.get_signed_bytes(url, authorization, wanted, most)
    }
    fn put_signed(&self, url: &str, authorization: &str, headers: &[(&str, &str)], body: &[u8]) -> Result<()> {
        self.demo.put_signed(url, authorization, headers, body)
    }
    fn post_signed(&self, url: &str, _: &str, body: &str) -> Result<String> {
        if self.away.load(Ordering::SeqCst) {
            return Err(Error::Network("away".into()));
        }
        self.told.lock().unwrap().push(format!("{url} {body}"));
        Ok(String::new())
    }
    fn download(&self, url: &str, dest: &Path, on: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        self.demo.download(url, dest, on)
    }
}

/// One of Crumpet's apps, and whoever uses it.
struct App {
    play: GogPlay,
    dirs: Dirs,
    keeper: Keeper,
    http: Arc<Gog>,
    signed_in: AtomicBool,
}

impl Player for App {
    fn dirs(&self) -> &Dirs {
        &self.dirs
    }
    fn http(&self) -> Arc<dyn Http> {
        self.http.clone()
    }
    fn keeper(&self) -> &Keeper {
        &self.keeper
    }
    fn gog_user(&self) -> Option<String> {
        self.signed_in.load(Ordering::SeqCst).then(|| ME.to_string())
    }
    fn owns_gog(&self, game: u64) -> bool {
        game == GAME
    }
    fn tells_time(&self) -> bool {
        true
    }
    fn uses_comet(&self) -> bool {
        false
    }
}

struct Device {
    folder: PathBuf,
    http: Arc<Gog>,
}

impl Device {
    fn new(name: &str) -> Device {
        let folder = std::env::temp_dir().join(format!("crumpet-gog-play-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(folder.join("config")).unwrap();
        let http = Gog { demo: DemoHttp, told: Mutex::default(), away: AtomicBool::new(false) };
        Device { folder, http: Arc::new(http) }
    }
    fn app(&self) -> App {
        let dirs = Dirs {
            config: self.folder.join("config"),
            cache: self.folder.join("cache"),
            applications: self.folder.join("apps"),
            menu: self.folder.join("menu"),
            ..Dirs::for_current_user()
        };
        let keeper = Keeper::new(Arc::new(FileVault::new(dirs.config.join("secrets.json"))));
        keeper.put(GOG, "demo-gog-lasting-key").unwrap();
        App { play: GogPlay::new(&dirs), dirs, keeper, http: self.http.clone(), signed_in: AtomicBool::new(true) }
    }
    fn waiting(&self) -> Vec<Session> {
        gog_played::waiting(&self.folder.join("config").join("gog-sessions.json"))
    }
    fn told(&self) -> Vec<String> {
        self.http.told.lock().unwrap().clone()
    }
    /// What the locks on games being played leave in the settings folder.
    fn marks(&self) -> usize {
        std::fs::read_dir(self.folder.join("config"))
            .unwrap()
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().starts_with("gog-playing-"))
            .count()
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

fn id() -> String {
    format!("gog:{GAME}")
}

#[test]
#[cfg(target_os = "linux")]
fn a_game_still_played_in_one_app_is_not_told_by_another() {
    let device = Device::new("two-apps");
    let (market, games) = (device.app(), device.app());
    let mut playing = market.play.starting(&market, &id(), 1_765_000_000).unwrap();
    market.play.played(&market, &mut playing, 300, false).unwrap();
    assert!(games.play.time_waits(&games));
    assert!(games.play.tell_time(&games).games.is_empty() && device.told().is_empty(), "it is still going");
    assert!(market.play.tell_time(&market).games.is_empty() && device.told().is_empty());
    market.play.played(&market, &mut playing, 120, true).unwrap();
    // Over: whichever app looks first tells it, once and whole.
    assert_eq!(games.play.tell_time(&games).games, [GAME].into());
    assert!(market.play.tell_time(&market).games.is_empty());
    let told = device.told();
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(told[0].contains(r#""time":7"#) && told[0].contains("1765000000"), "{told:?}");
    assert!(device.waiting().is_empty());
    assert_eq!(device.marks(), 0);
}

#[test]
#[cfg(target_os = "linux")]
fn a_time_cut_short_with_its_app_is_told_by_the_next() {
    let device = Device::new("cut-short");
    let market = device.app();
    let session = Session { user: ME.into(), game: GAME, started: 1_765_000_000, seconds: 600 };
    gog_played::keep_waiting(&device.folder.join("config").join("gog-sessions.json"), &[session]).unwrap();
    // The app ended with the game running: its mark is left, and nobody holds it.
    std::fs::write(device.folder.join("config").join(format!("gog-playing-{GAME}-1765000000.lock")), "").unwrap();
    device.http.away.store(true, Ordering::SeqCst);
    assert!(market.play.tell_time(&market).failed.is_some());
    assert_eq!(device.waiting().len(), 1, "GOG was not reached: it waits");
    device.http.away.store(false, Ordering::SeqCst);
    assert_eq!(market.play.tell_time(&market).games, [GAME].into());
    assert_eq!((device.told().len(), device.waiting().len(), device.marks()), (1, 0, 0));
}

#[test]
#[cfg(target_os = "linux")]
fn nothing_is_written_down_of_a_game_that_never_ran_or_of_someone_who_signed_out() {
    let device = Device::new("signed-out");
    let app = device.app();
    drop(app.play.starting(&app, &id(), 1_765_000_000).unwrap());
    assert_eq!((device.waiting().len(), device.marks()), (0, 0));
    assert!(app.play.starting(&app, "gog:7", 1_765_000_000).is_none(), "not a game the account owns");
    let mut playing = app.play.starting(&app, &id(), 1_765_000_001).unwrap();
    app.play.played(&app, &mut playing, 300, false).unwrap();
    assert_eq!(device.waiting().len(), 1);
    app.signed_in.store(false, Ordering::SeqCst);
    app.play.signed_out(&app);
    app.play.played(&app, &mut playing, 300, true).unwrap();
    assert!(device.waiting().is_empty());
    app.play.tell_time(&app);
    assert!(device.told().is_empty());
}

/// (One after another: the demonstration has one cloud for the whole run.)
#[test]
fn saves_are_kept_in_step_with_the_cloud() {
    saves_are_looked_at_sent_and_never_replaced_unasked();
    #[cfg(target_os = "linux")]
    what_was_agreed_before_is_carried_into_the_games_folder();
    #[cfg(unix)]
    a_game_installed_again_gets_its_saves_back_from_the_cloud();
}

fn saves_are_looked_at_sent_and_never_replaced_unasked() {
    let device = Device::new("saves");
    let app = device.app();
    assert_eq!(game_through_proton(&app, &id()), None, "it is not set up here");
    let folder = crate::winrun::folder_for(&app.dirs, &crate::install::gog::name_of(GAME, "windows"));
    let game = folder.join("prefix").join("drive_c").join("GOG Games").join("Starfall Tactics");
    let save = game.join("Saves").join("slot9.sav");
    std::fs::create_dir_all(save.parent().unwrap()).unwrap();
    std::fs::write(game.join(format!("goggame-{GAME}.info")), "{}").unwrap();
    std::fs::write(&save, "played here").unwrap();
    assert_eq!(game_through_proton(&app, &id()), Some(GAME));
    let saves = |keep| app.play.saves(&app, GAME, keep).unwrap().unwrap();
    assert_eq!(saves(None), Saves::Waiting { here: true, there: false });
    assert_eq!(saves(Some(Keep::Ask)), Saves::Moved { sent: 1, fetched: 0, kept_aside: false });
    assert_eq!(saves(None), Saves::InStep { files: 1 });
    // Played on another device, and here too: only the person's choice moves anything.
    crumpet_fetch::demo::demo_cloud_put("saves/slot9.sav", b"played elsewhere");
    std::fs::write(&save, "played here again").unwrap();
    assert_eq!(saves(Some(Keep::Ask)), Saves::Differ);
    assert_eq!(std::fs::read_to_string(&save).unwrap(), "played here again");
    assert_eq!(saves(Some(Keep::TheCloud)), Saves::Moved { sent: 0, fetched: 1, kept_aside: true });
    assert_eq!(std::fs::read_to_string(&save).unwrap(), "played elsewhere");
    // Signed out, the person is asked to sign in, not told of a fault.
    app.keeper.forget(GOG);
    let why = app.play.saves(&app, GAME, None).unwrap_err().to_string();
    assert!(why.contains("Sign in to GOG to keep your saves"), "{why}");
}

/// Where what was agreed with the account that is signed in is kept.
#[cfg(unix)]
fn agreed_beside(run: &Path) -> PathBuf {
    let files = std::fs::read_dir(run.parent().unwrap()).unwrap().flatten().map(|entry| entry.path());
    let mut agreed = files
        .filter(|file| file.file_name().unwrap().to_string_lossy().starts_with("saves-agreed-"))
        .collect::<Vec<_>>();
    assert_eq!(agreed.len(), 1);
    agreed.remove(0)
}

/// A game set up through Proton, with a save folder of its own, and its launcher.
#[cfg(unix)]
fn set_up(app: &App) -> (PathBuf, PathBuf) {
    let folder = crate::winrun::folder_for(&app.dirs, &crate::install::gog::name_of(GAME, "windows"));
    let game = folder.join("prefix").join("drive_c").join("GOG Games").join("Starfall Tactics");
    std::fs::create_dir_all(game.join("Saves")).unwrap();
    std::fs::write(game.join(format!("goggame-{GAME}.info")), "{}").unwrap();
    std::fs::write(folder.join("run"), "#!/bin/sh\n").unwrap();
    (folder.join("run"), game.join("Saves"))
}

#[cfg(unix)]
fn a_game_installed_again_gets_its_saves_back_from_the_cloud() {
    let device = Device::new("again");
    let app = device.app();
    let saves = |keep| app.play.saves(&app, GAME, keep).unwrap().unwrap();
    let (run, folder) = set_up(&app);
    let save = folder.join("again.sav");
    std::fs::write(&save, "forty hours").unwrap();
    assert!(matches!(saves(Some(Keep::Ask)), Saves::Moved { sent: 1, .. }));
    let agreed = agreed_beside(&run);
    let noted = std::fs::read(&agreed).unwrap();
    assert!(crate::install::remove_placed(&app.dirs, &run));
    // (As an earlier version kept what was agreed: in the settings, where it outlived
    // the game.)
    let before = app.dirs.config.join("cloud-saves").join(GAME.to_string()).join("agreed.json");
    std::fs::create_dir_all(before.parent().unwrap()).unwrap();
    std::fs::write(&before, &noted).unwrap();
    std::thread::sleep(Duration::from_millis(50));
    set_up(&app);
    assert_eq!(saves(None), Saves::Waiting { here: false, there: true });
    assert!(!before.exists());
    assert!(matches!(saves(Some(Keep::Ask)), Saves::Moved { sent: 0, fetched: 1.., .. }));
    assert_eq!(std::fs::read_to_string(&save).unwrap(), "forty hours");
    // Installed again and begun anew before the saves came: the person is asked, and
    // the end of a game replaces nothing in the cloud.
    assert!(crate::install::remove_placed(&app.dirs, &run));
    set_up(&app);
    std::fs::write(&save, "a new game").unwrap();
    assert_eq!(saves(Some(Keep::SendOnly)), Saves::Differ);
    assert_eq!(crumpet_fetch::demo::demo_cloud_get("saves/again.sav").as_deref(), Some(&b"forty hours"[..]));
    assert_eq!(saves(Some(Keep::Ask)), Saves::Differ);
}

/// What an earlier version noted of a game that was not removed since still holds:
/// nobody is asked about saves that did not change.
#[cfg(target_os = "linux")]
fn what_was_agreed_before_is_carried_into_the_games_folder() {
    let device = Device::new("carried");
    let app = device.app();
    let saves = |keep| app.play.saves(&app, GAME, keep).unwrap().unwrap();
    let (run, folder) = set_up(&app);
    if std::fs::metadata(&folder).and_then(|meta| meta.created()).is_err() {
        return; // This disk does not say when a folder was made.
    }
    std::fs::write(folder.join("carried.sav"), "played").unwrap();
    saves(Some(Keep::Ask));
    let agreed = agreed_beside(&run);
    let before = app.dirs.config.join("cloud-saves").join(GAME.to_string()).join("agreed.json");
    std::fs::create_dir_all(before.parent().unwrap()).unwrap();
    std::fs::copy(&agreed, &before).unwrap();
    std::fs::remove_file(&agreed).unwrap();
    assert!(matches!(saves(None), Saves::InStep { .. }));
    assert!(agreed.is_file() && !before.exists());
    // One that does not say whose it is, and speaks of another account's cloud: these
    // saves are not in this one, and go there.
    std::fs::remove_file(&agreed).unwrap();
    std::fs::write(folder.join("theirs.sav"), "of another account").unwrap();
    let unnamed = run.with_file_name("saves-agreed.json");
    let sum = crumpet_fetch::gog_titles::md5_hex(b"of another account");
    std::fs::write(&unnamed, format!(r#"{{"files":{{"saves/theirs.sav":["{sum}","elsewhere"]}}}}"#)).unwrap();
    assert!(matches!(saves(None), Saves::Waiting { here: true, .. } | Saves::Differ));
    assert!(matches!(saves(Some(Keep::ThisDevice)), Saves::Moved { sent: 1.., .. }));
    assert!(crumpet_fetch::demo::demo_cloud_get("saves/theirs.sav").is_some());
    assert!(agreed.is_file() && unnamed.is_file());
}
