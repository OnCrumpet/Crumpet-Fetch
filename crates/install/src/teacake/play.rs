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
    ask, find_runner, is_package, lists, root, runner_home, runner_to_install_with, set_up_engine, write_start,
    write_whole, Engine, Place, DROIDLOOM, DROIDLOOMS_PROGRAMS, ENGINE, RUN,
};
use crate::install::stage::{self, Stage};
use crate::install::{Dirs, ForApp};
use crate::side_program;
use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::http::Http;
use crumpet_fetch::library::InstalledApp;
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
const KNOWS_PLAY: &str = "0.2.0";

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
        let said = ask(&runner, &["google-play"], &mut || true).ok().and_then(|answer| answer.ok());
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
/// it then goes into Droidloom, by way of the system. Empty where there is nothing to ask.
pub fn before_microg(dirs: &Dirs, platform: &crumpet_fetch::platform::Platform) -> Vec<&'static str> {
    if !droidloom_is_here(dirs) {
        return Vec::new();
    }
    let mut said =
        vec!["microG goes into Droidloom, the Android on this computer. Your system asks for your password."];
    said.extend(crumpet_fetch::teacake::what_the_system_does(platform));
    said
}

/// Costs two starts of Teacake at most, and never starts Android.
pub fn microg_here(dirs: &Dirs) -> MicroG {
    microg_with(dirs, release(), crumpet_fetch::teacake::keeps_apart())
}

pub(super) fn microg_with(dirs: &Dirs, release: Option<Release>, apart: bool) -> MicroG {
    if droidloom_is_here(dirs) {
        let said = find_runner(dirs).and_then(|runner| ask(&runner, &["google-play"], &mut || true).ok()?.ok());
        return match said.as_ref().and_then(|said| said["state"].as_str()) {
            Some("microg") => MicroG::Here,
            // (Never by emptying Android.)
            Some("not_added") if said.as_ref().is_some_and(|said| said["start_over"] != true) => MicroG::CanBeAdded,
            _ => MicroG::NotOffered,
        };
    }
    let play = here_with(dirs, release, true);
    if play == PlayHere::Unknown || !apart {
        return MicroG::NotOffered;
    }
    let engines = find_runner(dirs).and_then(|runner| ask(&runner, &["engines"], &mut || true).ok()?.ok());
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

fn droidloom_is_here(dirs: &Dirs) -> bool {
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
    write_whole(&sent_for(dirs).join(package), &id)?;
    stage::on(Stage::InGooglePlay);
    let until = Instant::now() + wait;
    loop {
        if let Some(came) = look(dirs, &runner)?.into_iter().find(|came| came.package == package) {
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

/// The apps that have come from Google Play since the person was sent there for them, for a
/// client to put in the library. Each is given once. Costs nothing where none is awaited.
pub fn kept_from_play(dirs: &Dirs) -> Vec<Came> {
    let awaited = std::fs::read_dir(sent_for(dirs)).is_ok_and(|mut files| files.next().is_some());
    match find_runner(dirs) {
        Some(runner) if awaited => look(dirs, &runner).unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// Which of the awaited apps are in Droidloom now, without starting it. What starts each is
/// written, and it is awaited no longer.
fn look(dirs: &Dirs, runner: &Path) -> Result<Vec<Came>> {
    let Ok(listed) = ask(runner, &["list", "--no-start"], &mut || true)? else { return Ok(Vec::new()) };
    let awaited = std::fs::read_dir(sent_for(dirs)).into_iter().flatten().flatten();
    let mut came = Vec::new();
    for file in awaited {
        let package = file.file_name().to_string_lossy().to_string();
        if !is_package(&package) || lists(&listed, &package, Engine::Droidloom) != Some(true) {
            continue;
        }
        let id = std::fs::read_to_string(file.path()).unwrap_or_default().trim().to_string();
        let folder = root(dirs).join(&package);
        // (One that Crumpet put here from elsewhere keeps what it has.)
        let run = match folder.join(RUN) {
            run if run.is_file() => run,
            _ => write_start(dirs, runner, &folder, Engine::Droidloom, &package, "")?,
        };
        let name = listed.as_array().into_iter().flatten().find(|app| app["package"] == *package);
        let name = name.and_then(|app| app["label"].as_str()).filter(|name| !name.is_empty());
        let name = name.unwrap_or(&package).to_string();
        let _ = std::fs::remove_file(file.path());
        came.push(Came { id, package, name, run });
    }
    Ok(came)
}
