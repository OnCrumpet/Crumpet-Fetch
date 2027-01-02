//! Google Play on Linux, in the Android that Droidloom runs here, and microG.
//!
//! Google Play itself does everything that needs Google: signing in, paying, installing and
//! updating. Crumpet has Teacake open an app's page there, and then only looks whether the
//! app has come. No account, and no file of Google's, passes through Crumpet.
//!
//! ```text
//! Applications/Android/.runner/from-play/<package>   the person was sent to Google Play for
//!                                                    it: the id and name it goes by here
//! ```
//!
//! An app that came is kept like any other of Droidloom's (see [`super`]): what starts it has
//! a folder of its own, and it is removed by asking Teacake.

use super::{
    ask, find_runner, is_package, lists, newest, root, runner_home, runner_to_install_with, set_up_engine, write_start,
    Engine, Place, DROIDLOOM, DROIDLOOMS_PROGRAMS, ENGINE, RUN,
};
use crate::install::stage::{self, Stage};
use crate::install::{Dirs, ForApp};
use crate::side_program;
use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::games::Copy;
use crumpet_fetch::http::Http;
use crumpet_fetch::library::{InstalledApp, Library};
use crumpet_fetch::model::AppId;
use crumpet_fetch::platform::Arch;
use crumpet_fetch::teacake::{PlayHere, Release};
use crumpet_fetch::told::{Action, Told};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// How long to look for an app while its person is in Google Play. Other installs wait for
/// this one, and a large game takes longer anyway: it is found later (see [`kept_from_play`]).
const WAITS: Duration = Duration::from_secs(180);
const LOOKS_EVERY: Duration = Duration::from_secs(2);

/// How the library says such an app was installed: as its page does.
const HOW: &str = "Installed by its store";

/// The first version of Teacake that knows of Google Play.
const KNOWS_PLAY: &str = "0.1.4";

/// How long Teacake may take to say what is here, before nothing is known: whoever asks may be
/// about to open a window.
const ANSWERS_WITHIN: Duration = Duration::from_secs(5);

/// An app that has not come from Google Play in this long is not waited for any more.
const FORGOTTEN_AFTER: Duration = Duration::from_secs(30 * 24 * 60 * 60);

fn release() -> Option<Release> {
    crumpet_fetch::teacake::release(if cfg!(target_arch = "aarch64") { Arch::Aarch64 } else { Arch::X86_64 })
}

fn knows_play(release: Option<Release>) -> bool {
    release.is_some_and(|release| !crumpet_fetch::version::is_newer(KNOWS_PLAY, release.version))
}

/// What is known of Google Play on this computer. Costs a start of Teacake, a few hundredths
/// of a second, and never starts Android.
pub fn google_play_here(dirs: &Dirs) -> PlayHere {
    here_with(dirs, release(), std::env::var_os("WAYLAND_DISPLAY").is_some())
}

pub(super) fn here_with(dirs: &Dirs, release: Option<Release>, wayland: bool) -> PlayHere {
    // Where the person put Teacake here themselves, or it was fetched for another app. An
    // older one of the store's own is asked too: the newer one comes with the next install.
    if let Some(runner) = find_runner(dirs) {
        let said = told_soon(&runner, &["google-play"]);
        if let Some(said) = said {
            return understood(&said);
        }
        if !(runner.starts_with(root(dirs)) && knows_play(release)) {
            return PlayHere::Unknown;
        }
    }
    // None here that can tell, but one to fetch that could: then by what can be seen. It is
    // asked for real before anything is set up.
    match () {
        _ if !knows_play(release) => PlayHere::Unknown,
        _ if !wayland => PlayHere::NoWayland,
        _ => PlayHere::CanBeSetUp,
    }
}

/// What Teacake says of what is here, where it answers soon.
fn told_soon(runner: &Path, words: &[&str]) -> Option<serde_json::Value> {
    let until = Instant::now() + ANSWERS_WITHIN;
    ask(runner, words, &mut || Instant::now() < until).ok()?.ok()
}

fn understood(said: &serde_json::Value) -> PlayHere {
    match (said["problem"].as_str(), said["state"].as_str()) {
        (Some("processor"), _) => PlayHere::WrongProcessor,
        (Some("no_graphics"), _) => PlayHere::NoGraphics,
        (Some("no_wayland"), _) => PlayHere::NoWayland,
        // (A word this Crumpet does not know: no promise is made.)
        (Some(_), _) => PlayHere::Unknown,
        (None, Some("ready")) => PlayHere::Ready,
        (None, Some("no_droidloom" | "not_added" | "microg" | "needs_new_storage")) => {
            match said["start_over"] == true {
                true => PlayHere::StartsOver,
                false => PlayHere::CanBeSetUp,
            }
        }
        (None, _) => PlayHere::Unknown,
    }
}

/// What apps that use Google's services find here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum With {
    /// Google's own, with its store. In Droidloom only. With `start_over` where the person
    /// said yes to an Android that starts empty.
    GooglePlay { start_over: bool },
    /// The open-source stand-in, which has no store. In Droidloom where that is here, else
    /// in Teacake's own engine, which takes it at any time and without a password.
    MicroG,
}

/// What is known of microG here: whether the Android that new apps go to has it, or could.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MicroG {
    /// Nothing to offer: this Teacake knows nothing of it, or Android here cannot take it in.
    #[default]
    NotOffered,
    CanBeAdded,
    Here,
}

/// What to tell the person before microG is added, where that is more than a press of a button:
/// it goes into Droidloom, by way of the system, or what runs Android apps here comes with it.
/// Empty where there is nothing to ask.
pub fn before_microg(dirs: &Dirs, platform: &crumpet_fetch::platform::Platform) -> Vec<&'static str> {
    if !droidloom_is_here(dirs) {
        return match super::engines(dirs).is_empty() {
            true => vec!["What runs Android apps isn't on this computer yet, and comes with it. That can be up to about 650 MB to download."],
            false => Vec::new(),
        };
    }
    let mut said =
        vec!["microG goes into Droidloom, the Android on this computer. Your system asks for your password."];
    said.extend(crumpet_fetch::teacake::what_the_system_does(platform));
    said
}

/// Costs two starts of Teacake at most, and never starts Android.
pub fn microg_here(dirs: &Dirs, on_a_tv: bool) -> MicroG {
    microg_with(dirs, release(), crumpet_fetch::teacake::keeps_apart(), on_a_tv)
}

pub(super) fn microg_with(dirs: &Dirs, release: Option<Release>, apart: bool, on_a_tv: bool) -> MicroG {
    if droidloom_is_here(dirs) {
        let said = find_runner(dirs).and_then(|runner| told_soon(&runner, &["google-play"]));
        return match said.as_ref().and_then(|said| said["state"].as_str()) {
            Some("microg") => MicroG::Here,
            // (Never by emptying Android, nor where that cannot run. On a TV, no remote reaches the
            // window that asks for the password.)
            Some("not_added")
                if !on_a_tv
                    && said.as_ref().is_some_and(|said| said["start_over"] != true && said["problem"].is_null()) =>
            {
                MicroG::CanBeAdded
            }
            _ => MicroG::NotOffered,
        };
    }
    let play = here_with(dirs, release, true);
    if play == PlayHere::Unknown || !apart {
        return MicroG::NotOffered;
    }
    let engines = find_runner(dirs).and_then(|runner| told_soon(&runner, &["engines"]));
    let engines = engines.iter().filter_map(|said| said.as_array()).flatten();
    match engines.filter(|engine| engine["id"] == ENGINE).any(|engine| engine["services"] == "microg") {
        true => MicroG::Here,
        false => MicroG::CanBeAdded,
    }
}

/// Set Google Play or microG up. **Only after the person was told what comes and said yes:**
/// about 1.3 GB where Droidloom comes too, and on Arch Linux an update of the whole system; of
/// Google Play, that it is Google's software under Google's terms.
///
/// Whether the computer has to be restarted first. Can be stopped until the system asks for
/// the password, not after: that could leave its packages half installed.
pub fn set_up(http: &dyn Http, dirs: &Dirs, with: With, progress: side_program::Progress) -> Result<bool> {
    let place = Place { home: None, apart: crumpet_fetch::teacake::keeps_apart() };
    set_up_with(http, dirs, place, with, release(), progress)
}

pub(super) fn set_up_with(
    http: &dyn Http,
    dirs: &Dirs,
    place: Place,
    with: With,
    release: Option<Release>,
    progress: side_program::Progress,
) -> Result<bool> {
    let for_play = matches!(with, With::GooglePlay { .. });
    if for_play && !crumpet_fetch::teacake::SETS_UP_GOOGLE_PLAY {
        return Err(not_set_up(with, "This version of Crumpet doesn't set it up."));
    }
    // (One at a time, whichever Crumpet app asks: two of the system's installers at once.)
    let _ = std::fs::create_dir_all(runner_home(dirs));
    let Some(_turn) = crumpet_fetch::turn::Turn::now(&runner_home(dirs).join("set-up")) else {
        return Err(not_set_up(
            with,
            "Another Crumpet app is setting Android up right now. Try again when it has finished.",
        ));
    };
    let runner = runner_to_install_with(http, dirs, release, progress)?;
    stage::on(Stage::GettingReady);
    let name = with.name();
    let in_droidloom = for_play || droidloom_is_here(dirs);
    if !in_droidloom {
        if !place.apart {
            return Err(not_set_up(with, format!("{}.", crumpet_fetch::compat::NOT_KEPT_APART)));
        }
        let mut going = || progress(0, None);
        set_up_engine(dirs, &runner, &mut going)?;
        // (The one that set it up: an older one may put its own in its place.)
        let runner = newest(dirs, &runner, &mut going);
        ask(&runner, &["setup", ENGINE, "--with", name], &mut going)?.map_err(|(_, said)| refused(with, &said))?;
        return Ok(false);
    }
    let is = ask(&runner, &["google-play"], &mut || progress(0, None))?;
    let said = is.map_err(|_| not_set_up(with, "It needs a newer Teacake."))?;
    match (with, understood(&said), said["state"].as_str()) {
        (With::GooglePlay { .. }, PlayHere::Ready, _) | (With::MicroG, _, Some("microg")) => return Ok(false),
        (With::MicroG, PlayHere::Ready, _) => {
            return Err(not_set_up(
                with,
                "Android on this computer has Google Play already, and can only have one of the two.",
            ))
        }
        (_, PlayHere::CanBeSetUp, _) | (With::GooglePlay { start_over: true }, PlayHere::StartsOver, _) => {}
        (_, PlayHere::StartsOver, _) => return Err(android_in_use(with)),
        (With::MicroG, PlayHere::WrongProcessor | PlayHere::NoGraphics | PlayHere::NoWayland, _) => {
            return Err(not_set_up(with, "Droidloom, the Android on this computer, can't run here as things are."))
        }
        (_, PlayHere::Unknown, _) => return Err(not_set_up(with, "It needs a newer Teacake.")),
        (_, why, _) => return Err(not_set_up(with, format!("{}.", why.why_not(false).unwrap_or_default()))),
    }
    if !progress(0, None) {
        return Err(Error::Cancelled);
    }
    stage::on(if for_play { Stage::AddingGooglePlay } else { Stage::Installing });
    // (Not stopped once it has begun, whatever the person presses.)
    let mut words = vec!["setup", DROIDLOOM, "--with", name, "--agreed"]; // (not shown)
    if with == (With::GooglePlay { start_over: true }) && understood(&said) == PlayHere::StartsOver {
        words.push("--start-over"); // (not shown)
    }
    match ask(&runner, &words, &mut || true)? {
        Ok(done) => Ok(done["restart"] == true),
        Err((code, _)) if code == "cancelled" => Err(Error::Cancelled),
        Err((code, _)) if code == "needs_new_storage" => Err(android_in_use(with)),
        Err((_, said)) => Err(refused(with, &said)),
    }
}

impl With {
    /// As Teacake calls it.
    fn name(self) -> &'static str {
        match self {
            With::GooglePlay { .. } => "google-play",
            With::MicroG => "microg",
        }
    }
}

/// Is Droidloom, a whole Android of its own, on this computer?
pub fn droidloom_is_here(dirs: &Dirs) -> bool {
    dirs.programs.iter().any(|dir| dir.join(DROIDLOOMS_PROGRAMS[0]).is_file())
}

fn not_set_up(with: With, why: impl Into<String>) -> Error {
    Told::new(match with {
        With::GooglePlay { .. } => "Google Play could not be set up.",
        With::MicroG => "microG could not be set up.",
    })
    .detail(why)
    .into()
}

fn refused(with: With, said: &str) -> Error {
    let said = if said.is_empty() { "It stopped without saying why." } else { said };
    not_set_up(with, format!("Teacake said: {said}"))
}

fn android_in_use(with: With) -> Error {
    not_set_up(
        with,
        "Android on this computer already has apps, and was started without it. Adding it now would empty Android. Nothing was changed.",
    )
}

fn sent_for(dirs: &Dirs) -> PathBuf {
    runner_home(dirs).join("from-play") // (not shown)
}

/// An app that came from Google Play after the person was sent there for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Came {
    /// The id it goes by here.
    pub id: String,
    pub package: String,
    /// As Android names it.
    pub name: String,
    /// What starts it.
    pub run: PathBuf,
}

impl Came {
    /// What the library keeps of it, now that it is here. Google Play keeps it up to date, so
    /// its version is not followed here.
    pub fn entry(&self, now: u64) -> InstalledApp {
        let mut entry = InstalledApp {
            id: self.id.clone(),
            name: self.name.clone(),
            version: "latest".to_string(), // (not shown)
            label: HOW.to_string(),
            file: "Google Play".to_string(),
            installed_at: now,
            store_managed: true,
            ..Default::default()
        };
        entry.path = Some(self.run.display().to_string());
        entry
    }
}

/// Open an app's page in Google Play, and wait a while for the person to install it there.
/// What starts it, or `None` where it has not come yet: then [`kept_from_play`] finds it.
pub fn get_from_play(
    dirs: &Dirs,
    app: Option<ForApp>,
    package: &str,
    progress: side_program::Progress,
) -> Result<Option<PathBuf>> {
    get_within(dirs, app, package, WAITS, LOOKS_EVERY, progress)
}

pub(super) fn get_within(
    dirs: &Dirs,
    app: Option<ForApp>,
    package: &str,
    wait: Duration,
    every: Duration,
    progress: side_program::Progress,
) -> Result<Option<PathBuf>> {
    if !is_package(package) {
        return Err(Error::Unsupported("That is not an app on Google Play.".to_string()));
    }
    not_from_elsewhere(dirs, app, package)?;
    let runner = find_runner(dirs).ok_or_else(|| Told::new("This needs Teacake."))?;
    let mut going = || progress(0, None);
    stage::on(Stage::GettingReady);
    let opened = ask(&runner, &["google-play", package], &mut going)?;
    opened.map_err(|(code, said)| {
        let why = match code.as_str() {
            "no_wayland" => PlayHere::NoWayland.why_not(false).map(|why| format!("{why}.")),
            "no_google_play" => Some("Google Play isn't set up on this computer.".to_string()),
            _ => None,
        };
        let why = why.unwrap_or_else(|| format!("Teacake said: {said}"));
        Error::from(Told::new("Google Play did not open.").detail(why).action(Action::TryAgain))
    })?;
    let id = app.map_or_else(|| format!("play:{package}"), |app| app.id.to_string());
    std::fs::create_dir_all(sent_for(dirs))?;
    note_sent_for(dirs, package, &id)?;
    stage::on(Stage::InGooglePlay);
    let until = Instant::now() + wait;
    loop {
        if let Some(came) = look(dirs, &runner, Some(package))?.pop() {
            return Ok(Some(came.run));
        }
        let next = (Instant::now() + every).min(until);
        while Instant::now() < next {
            if !going() {
                // (It may be coming all the same: nobody can stop Google Play from here.)
                return Err(Error::Cancelled);
            }
            std::thread::sleep(Duration::from_millis(100).min(every));
        }
        if Instant::now() >= until {
            return Ok(None);
        }
    }
}

/// Start an app that is in Droidloom, whole Android and all, which can take a minute. `None`:
/// this is none of Droidloom's. `Some(Ok(false))`: the person removed it there, and what
/// started it here is gone now too.
pub fn start_in_droidloom(dirs: &Dirs, program: &Path) -> Option<Result<bool>> {
    let folder = super::folder_of(dirs, program).filter(|folder| Engine::of(folder) == Engine::Droidloom)?;
    let (package, runner) = (super::package_of(&folder)?, find_runner(dirs)?);
    Some(match ask(&runner, &["launch", &package, "--engine", DROIDLOOM], &mut || true) {
        Ok(Ok(_)) => Ok(true),
        Ok(Err((code, _))) if code == "not_installed" => {
            let _ = std::fs::remove_dir_all(&folder);
            Ok(false)
        }
        Ok(Err((_, said))) => Err(Told::new("{name} did not start.")
            .plain("This app did not start.")
            .detail(format!("Teacake said: {said}"))
            .into()),
        Err(e) => Err(e),
    })
}

/// An app goes by its Android name here, and can be here once: the one from F-Droid or its
/// makers is removed first, where the person wants the one from Google Play.
pub fn not_from_elsewhere(dirs: &Dirs, app: Option<ForApp>, package: &str) -> Result<()> {
    // (One that came from there, and has yet to reach the library, is that very app.)
    let came = sent_for(dirs).join(package).exists();
    let run = root(dirs).join(package).join(RUN);
    // (By what starts it: an entry from another device names nothing that is here.)
    let its_own = app.and_then(|app| app.here?.path.as_deref()).map(Path::new) == Some(&run);
    if came || its_own || !run.is_file() {
        return Ok(());
    }
    Err(Told::new("You have another version of this app.")
        .detail("It is in your Library. Remove it first to install the one from Google Play. That also deletes what you saved in it.")
        .into())
}

/// Remember that the person was sent to Google Play for this app. (Whole or not at all, and
/// under no name that could be another app's.)
fn note_sent_for(dirs: &Dirs, package: &str, id: &str) -> Result<()> {
    let new = runner_home(dirs).join("from-play.new"); // (not shown)
    std::fs::write(&new, id)?;
    Ok(std::fs::rename(new, sent_for(dirs).join(package))?)
}

pub(super) fn not_sent_for(dirs: &Dirs, package: &str) {
    let _ = std::fs::remove_file(sent_for(dirs).join(package));
}

/// The apps that have come from Google Play since the person was sent there for them, for a
/// client to put in the library. Each is given until the `library` has it, so that none is lost
/// where that could not be saved. Costs nothing where none is awaited.
pub fn kept_from_play(dirs: &Dirs, library: &Library) -> Vec<Came> {
    let mut awaited = Vec::new();
    for file in std::fs::read_dir(sent_for(dirs)).into_iter().flatten().flatten() {
        let package = file.file_name().to_string_lossy().to_string();
        let id = std::fs::read_to_string(file.path()).unwrap_or_default();
        let run = root(dirs).join(&package).join(RUN);
        let has_it = library.installed(id.trim()).is_some_and(|app| app.path.as_deref().map(Path::new) == Some(&run));
        let given_up = file
            .metadata()
            .and_then(|about| about.modified())
            .is_ok_and(|then| then.elapsed().is_ok_and(|long| long > FORGOTTEN_AFTER));
        match has_it || given_up {
            true => not_sent_for(dirs, &package),
            false => awaited.push(package),
        }
    }
    match find_runner(dirs) {
        Some(runner) if !awaited.is_empty() => look(dirs, &runner, None).unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// Which of the awaited apps are in Droidloom now (or whether this one is), without starting it.
/// What starts each is written.
fn look(dirs: &Dirs, runner: &Path, only: Option<&str>) -> Result<Vec<Came>> {
    let Ok(listed) = ask(runner, &["list", "--no-start"], &mut || true)? else { return Ok(Vec::new()) };
    let awaited = std::fs::read_dir(sent_for(dirs)).into_iter().flatten().flatten();
    let mut came = Vec::new();
    for file in awaited {
        let package = file.file_name().to_string_lossy().to_string();
        if only.is_some_and(|only| only != package) || !is_package(&package) {
            continue;
        }
        if lists(&listed, &package, Engine::Droidloom) != Some(true) {
            continue;
        }
        let id = std::fs::read_to_string(file.path()).unwrap_or_default().trim().to_string();
        let folder = root(dirs).join(&package);
        let run = match folder.join(RUN) {
            run if run.is_file() && Engine::of(&folder) == Engine::Droidloom => run,
            // (Put here from elsewhere meanwhile, in the other engine: that one stays as it is.)
            run if run.is_file() => continue,
            _ => write_start(dirs, runner, &folder, Engine::Droidloom, &package, "")?,
        };
        let name = listed.as_array().into_iter().flatten().find(|app| app["package"] == *package);
        let name = name.and_then(|app| app["label"].as_str()).filter(|name| !name.is_empty());
        let name = name.unwrap_or(&package).to_string();
        came.push(Came { id, package, name, run });
    }
    Ok(came)
}

/// The Android games of this library that are on this Linux, for a games library to show and
/// start. Only what its makers call a game is one: Google Play tells nothing of
/// an app, and a Teacake that does not pass on what the app says of itself names none.
/// Nothing is started to find out.
pub fn games_here(dirs: &Dirs, library: &[InstalledApp]) -> Vec<Copy> {
    let apps = library.iter().filter_map(|app| {
        let folder = super::folder_of(dirs, Path::new(app.path.as_deref()?))?;
        Some((app, super::package_of(&folder)?, Engine::of(&folder)))
    });
    let apps: Vec<_> = apps.collect();
    let Some(runner) = find_runner(dirs).filter(|_| !apps.is_empty()) else { return Vec::new() };
    let Some(listed) = told_soon(&runner, &["list", "--no-start"]) else { return Vec::new() };
    let listed: Vec<&serde_json::Value> = listed.as_array().into_iter().flatten().collect();
    let games = apps.into_iter().filter_map(|(app, package, engine)| {
        let said = listed.iter().find(|said| said["package"] == *package && said["engine"] == engine.name())?;
        let id = AppId::parse(&app.id).filter(|_| said["game"] == true)?;
        let icon = said["icon"].as_str().filter(|icon| Path::new(icon).is_absolute());
        let mut copy = Copy::new(id.source, id.key, app.name.as_str());
        (copy.installed, copy.icon) = (true, icon.unwrap_or_default().to_string());
        (copy.played, copy.last) = (app.played, app.last_played);
        Some(copy)
    });
    games.collect()
}

#[cfg(all(test, target_os = "linux"))]
mod tests;
