//! Android apps on Linux, set up through Teacake so that they just run.
//!
//! Teacake (github.com/OnCrumpet/Teacake, GPL-3.0-or-later) is a program of its own that
//! installs and starts Android apps. The apps run in an engine it fetches, APK Starter, a
//! Flatpak that is installed for this person alone, without a password. Where the person has
//! set up Droidloom, a whole Android, new apps run in that. Crumpet talks to Teacake
//! by its command line only (`teacake --json …`, its docs/INTERFACE.md).
//!
//! ```text
//! Applications/Android/.runner/teacake          Teacake, checked against a pinned SHA-256
//! Applications/Android/.runner/teacake.version  which version that is
//! Applications/Android/.runner/engine.version   which Teacake last set its engine up
//! Applications/Android/<package>/run            what starts the app
//! Applications/Android/<package>/signer         who signed the copy that is installed
//! Applications/Android/<package>/engine         what it runs in, where not APK Starter
//! ```
//!
//! Teacake stays at that one place whatever its version, since the entries it writes in the
//! app menu name it. The apps themselves, and what the person saves in them, are in the
//! engine's own folder, so an app is removed by asking Teacake, not by removing a folder.
//!
//! What is not left to Teacake:
//!
//! - **Which file it is.** It checks that a file is signed, not who by. Only a file whose
//!   checksum the source gives is installed. Where the source says which app it is of (a
//!   repository's signed list), only as that app; where it does not (a project's own
//!   releases), an update only as the app that is there.
//! - **Who made the update.** As on Android, a copy signed by somebody else does not take
//!   the place of the one that is there. (Teacake 0.1.0 and later refuse it too.) Who
//!   signed it is what a repository's list says, or for a project's own file what Teacake
//!   reads in it: the first copy is trusted, as Android trusts it.
//! - **Which engine.** The official APK Starter lacks what keeps the apps apart from the
//!   person's files, so it is not used here. Teacake 0.1.0 and later set it up only when
//!   told to; the copy a system has may be another.

use crate::install::stage::{self, Stage};
use crate::install::{journal, Dirs, ForApp};
use crate::side_program;
use crumpet_fetch::asset::AndroidNeeds;
use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::http::Http;
use crumpet_fetch::model::Asset;
use crumpet_fetch::platform::Arch;
use crumpet_fetch::teacake::Release;
use crumpet_fetch::told::{Helper, Told, NAME};
use std::path::{Path, PathBuf};
use std::process::Command;

/// The name of what starts an installed app, inside its folder.
const RUN: &str = "run";
/// The engine Teacake fetches, as it calls it.
const ENGINE: &str = "apk-starter"; // (not shown)
/// The whole Android the person may have set up, as Teacake calls it, and what Teacake needs
/// to install apps in it and to remove them.
const DROIDLOOM: &str = "droidloom"; // (not shown)
const DROIDLOOMS_PROGRAMS: [&str; 2] = ["droidloomctl", "adb"];
/// The same, as Flatpak does, and the branch Teacake's own build of it is on.
const FLATPAK: (&str, &str) = ("io.github.Jimbambuli.ApkStarter", "teacake");

/// Where Android apps and what runs them are kept.
pub fn root(dirs: &Dirs) -> PathBuf {
    dirs.applications.join("Android")
}

fn runner_home(dirs: &Dirs) -> PathBuf {
    root(dirs).join(".runner")
}

/// Is this path what starts an Android app the store set up, wherever its Applications
/// folder is? (See [`folder_of`], which knows where.)
pub(crate) fn is_launcher(path: &Path) -> bool {
    path.file_name().is_some_and(|name| name == RUN)
        && path.ancestors().nth(2).and_then(Path::file_name).is_some_and(|name| name == "Android")
}

/// Is this file what starts an Android app the store set up? Then its folder.
pub fn folder_of(dirs: &Dirs, program: &Path) -> Option<PathBuf> {
    let folder = program.parent()?;
    let ours = folder.parent()? == root(dirs)
        && program.file_name().is_some_and(|name| name == RUN)
        && package_of(folder).is_some();
    ours.then(|| folder.to_path_buf())
}

/// The Android apps of this library, for the catalog to know (see
/// `Catalog::know_android_here`). One that is in the library alone, which came from another
/// device, is named without a package: nothing of it is here to hold another version back.
pub fn here(dirs: &Dirs, library: &crumpet_fetch::library::Library) -> Vec<crumpet_fetch::catalog::AndroidHere> {
    let apps = library.library.iter().filter_map(|app| {
        let known = |package: String, droidloom| crumpet_fetch::catalog::AndroidHere {
            id: app.id.clone(),
            package,
            file: app.file.clone(),
            droidloom,
        };
        match app.path.as_deref() {
            Some(run) => {
                let folder = folder_of(dirs, Path::new(run))?;
                Some(known(package_of(&folder)?, Engine::of(&folder) == Engine::Droidloom))
            }
            // (Its label begins with the kind of file it was. What is from Google Play is
            // nothing else, and had no file.)
            None => {
                let kind = crumpet_fetch::asset::Format::Apk.label();
                let from_play = app.id.starts_with("play:"); // (not shown)
                let was = from_play || app.label.split(" · ").next() == Some(kind);
                was.then(|| known(String::new(), false))
            }
        }
    });
    apps.collect()
}

/// The Android package an app's folder is named after.
fn package_of(folder: &Path) -> Option<String> {
    folder.file_name().map(|name| name.to_string_lossy().to_string()).filter(|name| is_package(name))
}

/// What an app runs in. It stays there: what was saved in it is there too.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Engine {
    ApkStarter,
    Droidloom,
}

impl Engine {
    fn name(self) -> &'static str {
        match self {
            Engine::ApkStarter => ENGINE,
            Engine::Droidloom => DROIDLOOM,
        }
    }

    /// The one that the app in this folder is in.
    fn of(folder: &Path) -> Engine {
        let said = std::fs::read_to_string(folder.join("engine")).unwrap_or_default(); // (not shown)
        if said.trim() == DROIDLOOM {
            Engine::Droidloom
        } else {
            Engine::ApkStarter
        }
    }

    /// The one for an app that goes to this folder: where it is, or for a new one Droidloom
    /// where that is here and takes it (see `compat::in_droidloom`, which its page goes by).
    fn to_install_in(dirs: &Dirs, folder: &Path, asset: &Asset) -> Engine {
        if folder.join(RUN).is_file() {
            return Engine::of(folder);
        }
        let takes = asset.info.as_ref().is_none_or(crumpet_fetch::compat::droidloom_takes);
        if takes && has_droidloom(dirs) {
            Engine::Droidloom
        } else {
            Engine::ApkStarter
        }
    }
}

/// Is Droidloom on this computer, with what Teacake needs for it?
fn has_droidloom(dirs: &Dirs) -> bool {
    DROIDLOOMS_PROGRAMS.iter().all(|program| dirs.programs.iter().any(|dir| dir.join(program).is_file()))
}

fn is_package(name: &str) -> bool {
    crumpet_fetch::model::valid_key(crumpet_fetch::model::SourceKind::FDroid, name)
}

/// Teacake, if it is here already: the store's own copy, else one the system has.
pub fn find_runner(dirs: &Dirs) -> Option<PathBuf> {
    let own = runner_home(dirs).join("teacake");
    std::iter::once(own).chain(dirs.programs.iter().map(|dir| dir.join("teacake"))).find(|path| path.is_file())
}

/// Teacake to install an app with: the one that is here, else it is fetched. The store's
/// own copy is fetched again where it is of an older version than this Crumpet goes with; if
/// that cannot be had, the one that is here does. (A newer one, which another Crumpet app
/// fetched, stays: what it mended would be undone.)
fn runner_to_install_with(
    http: &dyn Http,
    dirs: &Dirs,
    release: Option<Release>,
    progress: side_program::Progress,
) -> Result<PathBuf> {
    // One at a time: another Crumpet app may be fetching it to the same place.
    let _turn = release.map(|_| {
        let _ = std::fs::create_dir_all(runner_home(dirs));
        crumpet_fetch::turn::Turn::wait(&runner_home(dirs).join("teacake"))
    });
    let here = find_runner(dirs);
    let (Some(release), None | Some(true)) = (release, here.as_ref().map(|here| here.starts_with(root(dirs)))) else {
        return here.ok_or_else(|| {
            Told::new("This needs Teacake.")
                .detail("Teacake is what runs Android apps on Linux. It isn't on this computer, and Crumpet Market has no version of it to fetch yet.")
                .into()
        });
    };
    let version = runner_home(dirs).join("teacake.version"); // (not shown)
    let new_enough = |is: String| {
        let is = is.trim();
        !is.is_empty() && !crumpet_fetch::version::is_newer(release.version, is)
    };
    if here.is_some() && std::fs::read_to_string(&version).is_ok_and(new_enough) {
        return Ok(here.unwrap_or_default());
    }
    match (fetch_runner(http, dirs, release, progress), here) {
        (Ok(runner), _) => {
            // (Not written: it is fetched again next time, and works all the same.)
            let _ = std::fs::write(version, release.version);
            Ok(runner)
        }
        (Err(e), Some(here)) if !matches!(e, Error::Cancelled) => {
            journal::note(format!("Teacake could not be updated: {e}")); // (not shown)
            Ok(here)
        }
        (Err(e), _) => Err(e),
    }
}

/// Fetch Teacake, check that it is the file that was pinned, and put it in place.
fn fetch_runner(http: &dyn Http, dirs: &Dirs, release: Release, progress: side_program::Progress) -> Result<PathBuf> {
    let home = runner_home(dirs);
    std::fs::create_dir_all(&home)?;
    let parcel = home.join("teacake.tar.gz");
    let actual = http.download(release.url, &parcel, progress)?;
    if !actual.eq_ignore_ascii_case(release.sha256) {
        let _ = std::fs::remove_file(&parcel);
        return Err(Error::DigestMismatch { expected: release.sha256.to_string(), actual });
    }
    // One file is wanted out of it: the program, straight in the archive's one folder.
    // Whole, and allowed to run, before it has its name: apps may be starting by the one
    // that is there.
    let coming = home.join("teacake.coming"); // (not shown)
    let mut found = false;
    let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(std::fs::File::open(&parcel)?));
    for entry in archive.entries()? {
        let mut entry = entry?;
        let path = entry.path()?.to_path_buf();
        if path.components().count() == 2 && path.ends_with("teacake") && entry.header().entry_type().is_file() {
            let mut out = std::fs::File::create(&coming)?;
            std::io::copy(&mut entry, &mut out)?;
            out.sync_all()?;
            found = true;
            break;
        }
    }
    let _ = std::fs::remove_file(&parcel);
    if !found {
        return Err(Error::Parse("Teacake was not in the file that was fetched.".to_string()));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&coming, std::fs::Permissions::from_mode(0o755))?;
    }
    let runner = home.join("teacake");
    std::fs::rename(&coming, &runner)?;
    Ok(runner)
}

/// What Teacake answered: what it was asked for, or its word for what went wrong and what
/// it said of it.
type Answer = std::result::Result<serde_json::Value, (String, String)>;

/// Ask Teacake something and wait. `Err` only where it could not be asked, or was stopped.
fn ask(runner: &Path, words: &[&str], going: &mut dyn FnMut() -> bool) -> Result<Answer> {
    let mut command = Command::new(runner);
    command.arg("--json").args(words);
    // (What the store's own AppImage says of itself is not about Teacake.)
    for name in crate::install::APPIMAGE_SAYS {
        command.env_remove(name);
    }
    let mut last = String::new();
    let said = side_program::run(
        command,
        &|_| None,
        &mut |line| {
            journal::note(line);
            last = line.to_string();
            Ok(())
        },
        going,
    )?;
    let answer: serde_json::Value = serde_json::from_str(said.out.trim()).unwrap_or_default();
    if said.ended_well && answer["ok"] == true {
        return Ok(Ok(answer["data"].clone()));
    }
    let of = |what: &str| answer["error"][what].as_str().unwrap_or_default().to_string();
    let message = Some(of("message")).filter(|said| !said.is_empty()).unwrap_or(last);
    journal::note(format!("Teacake: {} {message}", of("code"))); // (not shown)
    Ok(Err((of("code"), message)))
}

/// Why it was not installed, with what Teacake said.
fn refused(said: &str) -> Error {
    let said = if said.is_empty() { "It stopped without saying why." } else { said };
    not_installed(format!("Teacake said: {said}"))
}

/// The same, with what was found out here.
fn not_installed(why: impl Into<String>) -> Error {
    Told::new(format!("{NAME} could not be installed.")).plain("This could not be installed.").detail(why).into()
}

/// The builds of the engine on this computer: the branch each is on, and which state of it
/// is in use (what Flatpak's `active` link names).
/// The branch is after the processor, as Flatpak names a build: `x86_64/teacake`.
fn engines(dirs: &Dirs) -> Vec<(String, PathBuf)> {
    let inside = |folder: PathBuf| std::fs::read_dir(folder).into_iter().flatten().flatten();
    let processors = dirs.flatpak_roots.iter().flat_map(|root| inside(root.join("app").join(FLATPAK.0)));
    let branches = processors.flat_map(|processor| {
        let name = processor.file_name().to_string_lossy().to_string();
        inside(processor.path()).map(move |branch| (name.clone(), branch))
    });
    branches
        .filter_map(|(processor, branch)| {
            let active = branch.path().join("active");
            let state = std::fs::read_link(&active).ok().or_else(|| active.exists().then(PathBuf::new))?;
            Some((format!("{processor}/{}", branch.file_name().to_string_lossy()), state))
        })
        .collect()
}

fn is_own(build: &str) -> bool {
    build.split_once('/').is_some_and(|(_, branch)| branch == FLATPAK.1)
}

/// Teacake's own build, of these.
fn own(engines: &[(String, PathBuf)]) -> Option<&PathBuf> {
    engines.iter().find(|(build, _)| is_own(build)).map(|(_, state)| state)
}

/// Is there no engine on this computer any more, that an Android app could run in?
fn engine_is_gone(dirs: &Dirs) -> bool {
    engines(dirs).is_empty()
}

/// The same of Droidloom.
fn droidloom_is_gone(dirs: &Dirs) -> bool {
    !dirs.programs.iter().any(|dir| dir.join(DROIDLOOMS_PROGRAMS[0]).is_file())
}

/// Is an Android app of this entry still here: the one it starts, or one that a version
/// for Linux took the place of? Asked after `install::remove_app`, which only Teacake can
/// do for these: then the entry stays too, as nothing else leads to the app. (Not where
/// another entry of the `library` has it. This one may be in there still.)
pub fn is_still_here(
    dirs: &Dirs,
    library: &crumpet_fetch::library::Library,
    entry: &crumpet_fetch::library::InstalledApp,
) -> bool {
    entry.path.iter().chain(&entry.left_behind).any(|path| {
        let run = Path::new(path);
        !crate::install::started_by_another(library, &entry.id, run) && folder_of(dirs, run).is_some() && run.is_file()
    })
}

/// What stays on this computer when this app is removed now, for the person to know: it, or
/// its engine, was removed without Crumpet. Both Flatpak and APK Starter's own window then
/// keep things unless they are told not to, and nobody is left to ask for them.
/// Asked before removing it.
pub fn stays_behind(dirs: &Dirs, program: &Path) -> Option<&'static str> {
    let folder = folder_of(dirs, program)?;
    let package = package_of(&folder)?;
    if Engine::of(&folder) == Engine::Droidloom {
        return droidloom_is_gone(dirs).then_some("Droidloom had been removed before. This app and what you saved in it may still be there, and come back with it.");
    }
    if engine_is_gone(dirs) {
        return Some("APK Starter had been removed before. This app and what you saved in it may still be in its folder, and come back with it.");
    }
    let runner = find_runner(dirs)?;
    (!takes_what_was_kept(&runner) && has_app(&runner, &package, Engine::ApkStarter) == Some(false))
        .then_some("This app had been removed from APK Starter before. What you saved in it may still be there.")
}

/// Which version of Teacake this is (`teacake 0.1.1`). `None`: it did not say.
fn version_of(runner: &Path, going: &mut dyn FnMut() -> bool) -> Option<String> {
    let mut command = Command::new(runner);
    command.arg("--version");
    let said = side_program::run(command, &|_| None, &mut |_| Ok(()), going).ok()?;
    // (Not one of another program that has the same name.)
    said.out.trim().strip_prefix("teacake ").map(str::to_string)
}

/// The newer of this Teacake and the one that the system has.
fn newest(dirs: &Dirs, runner: &Path, going: &mut dyn FnMut() -> bool) -> PathBuf {
    let systems = dirs.programs.iter().map(|dir| dir.join("teacake")).find(|path| path.is_file());
    let newer = systems.filter(|systems| systems != runner).filter(|systems| {
        let (theirs, this) = (version_of(systems, going), version_of(runner, going));
        theirs
            .zip(this)
            .and_then(|(theirs, this)| crumpet_fetch::version::compare(&theirs, &this))
            .is_some_and(|it| it.is_gt())
    });
    newer.unwrap_or_else(|| runner.to_path_buf())
}

/// Is the engine that is here the build that goes with this Teacake? `None`: it did not say.
fn engine_belongs_to(runner: &Path, going: &mut dyn FnMut() -> bool) -> Option<bool> {
    let engines = ask(runner, &["engines"], going).ok()?.ok()?;
    engines.as_array()?.iter().find(|engine| engine["id"] == ENGINE)?["matches"].as_bool()
}

/// Teacake 0.1.1 and later take what was saved in an app away also where the app itself is
/// gone, and have a word for one of which nothing is there (`not_installed`).
fn takes_what_was_kept(runner: &Path) -> bool {
    version_of(runner, &mut || true).is_some_and(|is| !crumpet_fetch::version::is_newer("0.1.1", &is))
}

/// Has the engine this app? `None`: Teacake could not say.
fn has_app(runner: &Path, package: &str, engine: Engine) -> Option<bool> {
    let listed = ask(runner, &["list"], &mut || true).ok()?.ok()?;
    lists(&listed, package, engine)
}

fn lists(listed: &serde_json::Value, package: &str, engine: Engine) -> Option<bool> {
    Some(listed.as_array()?.iter().any(|app| app["package"] == *package && app["engine"] == engine.name()))
}

/// Not while a program `apk-starter` is on this computer. Teacake uses that before any
/// Flatpak, and it keeps apps of its own, elsewhere.
fn no_other_engine(dirs: &Dirs) -> Result<()> {
    if !dirs.programs.iter().any(|dir| dir.join(ENGINE).is_file()) {
        return Ok(());
    }
    Err(Told::new("Remove the other copy of APK Starter first.")
        .detail("The program apk-starter is on this computer. Teacake would use it instead of its own build, which is the one that keeps apps apart from your files.")
        .into())
}

/// Take away the builds of the engine that `setup` put here in place of Teacake's own: it
/// would run every Android app the person opens in them, and they keep none apart. (Those
/// that were here before are the person's. What Flatpak fetched for them to run in stays:
/// Teacake's own build needs the same.) Whether none is left.
fn take_back(dirs: &Dirs, before: &[(String, PathBuf)]) -> bool {
    let new = |build: &String| !is_own(build) && !before.iter().any(|(there, _)| there == build);
    for (build, _) in engines(dirs).iter().filter(|(build, _)| new(build)) {
        let name = format!("app/{}/{build}", FLATPAK.0); // (not shown)
        let mut command = Command::new(&dirs.flatpak);
        command.args(["uninstall", "--user", "--noninteractive", &name]);
        let mut said = |line: &str| {
            journal::note(line);
            Ok(())
        };
        let done = side_program::run(command, &|_| None, &mut said, &mut || true);
        journal::note(format!("Took {name} back: {}", done.is_ok_and(|said| said.ended_well)));
        // (not shown)
    }
    !engines(dirs).iter().any(|(build, _)| new(build))
}

/// Have the engine there that goes with this Teacake.
fn set_up_engine(dirs: &Dirs, runner: &Path, going: &mut dyn FnMut() -> bool) -> Result<()> {
    no_other_engine(dirs)?;
    // (Asked, not looked for: what is known of it may be its name alone.)
    let flatpak = Command::new(&dirs.flatpak).arg("--version").stdin(std::process::Stdio::null()).output();
    if flatpak.is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound) {
        return Err(crate::said::needs(
            crumpet_fetch::compat::NO_FLATPAK,
            "Android apps run in APK Starter, which is a Flatpak.",
            Helper::Flatpak,
        ));
    }
    // (One at a time: an app may be installed while the engine is being renewed.)
    const TURN: &str = "engine"; // (not shown)
    let _turn = turn_at(dirs, TURN, going)?;
    // (Teacake puts its own build over a newer one too, and there is one for all of them.)
    let runner = &newest(dirs, runner, going);
    // An engine that is there is only ever renewed by being set up again: so it is, once
    // for each version of Teacake.
    let version = side_program::run(
        {
            let mut command = Command::new(runner);
            command.arg("--version");
            command
        },
        &|_| None,
        &mut |_| Ok(()),
        going,
    )?;
    let version = version.out.trim().to_string();
    let mark = runner_home(dirs).join("engine.version"); // (not shown)
    let before = engines(dirs);
    if own(&before).is_some()
        && !version.is_empty()
        && std::fs::read_to_string(&mark).is_ok_and(|is| is.trim() == version)
    {
        return Ok(());
    }
    stage::on(Stage::GettingReady);
    let asked = ask(runner, &["setup", ENGINE], going);
    let after = engines(dirs);
    let taken_back = take_back(dirs, &before);
    let asked = asked?;
    if own(&after).is_none() {
        let told = Told::new("What Android apps need to run here could not be set up.");
        const OWN: &str = "Teacake's own build of APK Starter could not be fetched. Without it, Android apps would not be kept apart from your files.";
        return Err(match asked {
            Err((_, said)) => {
                told.detail(format!("Teacake said: {said}")).action(crumpet_fetch::told::Action::TryAgain)
            }
            // (No "Try again": where that build was never published it cannot help.)
            Ok(_) if taken_back => told.detail(OWN),
            Ok(_) => told.detail(format!("{OWN} The official APK Starter was installed instead, and is still there.")),
        }
        .into());
    }
    match asked {
        // It says so too where its own build could not be had, and the official one was put
        // beside the older of its own. Then this is tried again with the next app, unless it
        // says that the one that is here is right.
        Ok(_)
            if own(&before) == own(&after)
                && after.iter().any(|(build, _)| !is_own(build))
                && engine_belongs_to(runner, going) != Some(true) =>
        {
            journal::note("The engine may not have been updated"); // (not shown)
        }
        // (Not written: it is set up again next time.)
        Ok(_) => drop(std::fs::create_dir_all(runner_home(dirs)).and_then(|()| std::fs::write(mark, version))),
        // The one that is there does until a newer can be had.
        Err((_, said)) => journal::note(format!("The engine could not be updated: {said}")), // (not shown)
    }
    Ok(())
}

/// The app a file of F-Droid's is of, by the name F-Droid gives it: `<package>_<code>.apk`.
/// (No other source's: anybody can name a file so.)
fn asked_for(asset: &Asset) -> Option<String> {
    let file = asset.url.rsplit('/').next()?.strip_suffix(".apk")?;
    let package = file.rsplit_once('_').map(|(package, _)| package)?;
    (crumpet_fetch::source::fdroid::is_its_own(asset) && is_package(package)).then(|| package.to_string())
}

/// Which app a file has to be of.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Wanted {
    /// This one: a repository's signed list says so.
    Package(String),
    /// Whichever it says it is: a project's own file, which this device had none of before.
    ItsOwn,
    /// The one that is here, as an update from its project.
    SameAs(String),
}

/// Which app the file has to be of, by the app the person asked for.
fn wanted(dirs: &Dirs, app: Option<ForApp>, asset: &Asset) -> Wanted {
    use crumpet_fetch::model::{AppId, SourceKind};
    let id = app.and_then(|app| AppId::parse(app.id));
    let listed = id.and_then(|id| match id.source {
        SourceKind::FDroid => Some(id.key),
        SourceKind::Repo => id.key.split_once('/').map(|(_, package)| package.to_string()),
        _ => None,
    });
    if let Some(package) = listed.filter(|package| is_package(package)).or_else(|| asked_for(asset)) {
        return Wanted::Package(package);
    }
    let here = app.and_then(|app| app.here).and_then(|here| here.path.as_deref()).map(Path::new);
    match here.and_then(|run| folder_of(dirs, run)).as_deref().and_then(package_of) {
        Some(package) => Wanted::SameAs(package),
        None => Wanted::ItsOwn,
    }
}

/// Install the app in `file`, which was fetched from `asset`'s address and found to be the
/// file its source publishes, and give what starts it. `app` is the one the person asked for.
pub(crate) fn install(
    http: &dyn Http,
    dirs: &Dirs,
    app: Option<ForApp>,
    asset: &Asset,
    file: &Path,
    progress: side_program::Progress,
) -> Result<PathBuf> {
    let arch = if cfg!(target_arch = "aarch64") { Arch::Aarch64 } else { Arch::X86_64 };
    let home = std::env::var_os("HOME").map(PathBuf::from); // (not shown)
    let wanted = wanted(dirs, app, asset);
    let place = Place { home: home.as_deref(), apart: crumpet_fetch::teacake::keeps_apart() };
    install_with(http, dirs, place, wanted, asset, file, crumpet_fetch::teacake::release(arch), progress)
}

/// What is to be known of this computer to install an app.
#[derive(Debug, Clone, Copy)]
struct Place<'a> {
    /// The person's own folder.
    home: Option<&'a Path>,
    /// Teacake's own engine can keep apps apart here.
    apart: bool,
}

/// Is there anything the person saved in this app, from a time that it was here before?
/// APK Starter's own window keeps that when it removes an app, unless it is told not to.
/// Where it cannot be looked for, there may be. (In either of the two places that it keeps
/// apps' own files in, with and without Teacake's fixes.)
fn may_have_saves(home: Option<&Path>, package: &str) -> bool {
    let of = |home: &Path| home.join(".var/app").join(FLATPAK.0).join("data"); // (not shown)
    home.is_none_or(|home| {
        ["data", "sandbox"].iter().any(|kind| of(home).join(kind).join(package).try_exists().unwrap_or(true))
    })
}

/// Is Droidloom free of an app of this name that Crumpet did not put there? One the person
/// got there by other means is theirs: this one would go over it, and removing this one
/// would take theirs away with all that is saved in it. (`coming` says who signed the one
/// that was being installed here when that was cut off: it may be there, and no one's else.)
fn free_in_droidloom(
    runner: &Path,
    package: &str,
    coming: &Path,
    signer: &str,
    going: &mut dyn FnMut() -> bool,
) -> Result<()> {
    // (This starts Droidloom, where it does not run.)
    let listed = ask(runner, &["list"], going)?.map_err(|(_, said)| refused(&said))?;
    let cut_off = !signer.is_empty() && std::fs::read_to_string(coming).is_ok_and(|by| by.trim() == signer);
    match lists(&listed, package, Engine::Droidloom) {
        Some(false) => Ok(()),
        Some(true) if cut_off => Ok(()),
        Some(true) => Err(not_installed(
            "This app is in Droidloom already, and Crumpet Market has no record of putting it there. Remove it in Droidloom first. That also deletes what you saved in it.",
        )),
        None => Err(refused("")),
    }
}

/// Wait until no other Crumpet app is at the same thing, be it an app or the engine, unless
/// the person stops.
fn turn_at(dirs: &Dirs, what: &str, going: &mut dyn FnMut() -> bool) -> Result<crumpet_fetch::turn::Turn> {
    let _ = std::fs::create_dir_all(runner_home(dirs));
    loop {
        if let Some(turn) = crumpet_fetch::turn::Turn::now(&runner_home(dirs).join(what)) {
            return Ok(turn);
        }
        if !going() {
            return Err(Error::Cancelled);
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

#[allow(clippy::too_many_arguments)]
fn install_with(
    http: &dyn Http,
    dirs: &Dirs,
    place: Place,
    wanted: Wanted,
    asset: &Asset,
    file: &Path,
    release: Option<Release>,
    progress: side_program::Progress,
) -> Result<PathBuf> {
    // Who signed it, by the source's signed list, held against who signed the copy that is
    // here. (Before anything else: it needs nothing fetched.)
    let mut needs = asset.info.as_ref().and_then(|info| info.android.clone()).unwrap_or_default();
    if let Wanted::Package(package) = &wanted {
        same_signer(&root(dirs).join(package), &needs)?;
    }

    let runner = runner_to_install_with(http, dirs, release, progress)?;
    let mut going = || progress(0, None);
    let path = file.to_string_lossy().to_string();
    // What the file says it is, before the engine is fetched for it.
    let info = ask(&runner, &["info", &path], &mut going)?.map_err(|(_, said)| refused(&said))?;
    let package = info["package"].as_str().unwrap_or_default().to_string();
    match &wanted {
        Wanted::Package(asked) if *asked != package => {
            return Err(not_installed("The file is of another app than the one that was asked for."));
        }
        // (An app that changed its name is another to Android too, and starts out empty.)
        Wanted::SameAs(here) if *here != package => {
            return Err(not_installed(
                "The new version calls itself another app, so it would not take this one's place.",
            ));
        }
        // (It names a folder.)
        _ if !is_package(&package) => return Err(not_installed("The file does not say which app it is.")),
        _ => {}
    }
    if info["compatible"] != true {
        return Err(not_installed("The app has no code that this computer can run."));
    }
    if info["has_window"] == false {
        return Err(not_installed("It is an add-on for another app, with no window of its own."));
    }
    let folder = root(dirs).join(&package);
    if !matches!(wanted, Wanted::Package(_)) {
        // No list says who signs a project's own file: what the file itself says is held
        // against the copy that is here, wherever that came from.
        needs.signers = signers_in(&info).ok_or_else(|| {
            not_installed("It could not be found out who signed the file. A newer Teacake may be needed for that.")
        })?;
    }
    // From here on what is known of the app stays so: no other Crumpet app installs it now.
    let _turn = turn_at(dirs, &package, &mut going)?;
    same_signer(&folder, &needs)?;
    let signer = needs.signers.first().cloned().unwrap_or_default();
    let engine = Engine::to_install_in(dirs, &folder, asset);
    let is_new = !folder.join(RUN).is_file();
    if engine == Engine::ApkStarter && !place.apart {
        return Err(not_installed(format!("{}.", crumpet_fetch::compat::NOT_KEPT_APART)));
    }
    match engine {
        Engine::ApkStarter => set_up_engine(dirs, &runner, &mut going)?,
        // (Teacake starts it.)
        Engine::Droidloom => stage::on(Stage::GettingReady),
    }
    stage::on(Stage::Installing);
    // The engine has an app before it is done with it. Stopped there, or with a full disk,
    // an app that was not here before is taken out again: nothing else would lead to it.
    // Teacake deletes what is saved in an app with it, so not where there may be something
    // from an earlier time: then the app stays, and installing it again goes on from there.
    // (Nor in Droidloom, where that cannot be looked for: there the app is in the app menu,
    // and in Android's own settings.)
    let new_there = is_new && engine == Engine::ApkStarter;
    let there = if new_there { has_app(&runner, &package, engine) } else { None };
    let saves = may_have_saves(place.home, &package);
    let new = new_there && there == Some(false) && !saves;
    // Whose saves those are nobody knows here: the first to call their app the same would
    // have them. (A list that is signed says whose the name is.)
    if new_there && there != Some(true) && saves && wanted == Wanted::ItsOwn {
        return Err(not_installed(format!(
            "What was saved in an app of the same name is still here, and this one could read it. To delete it: {} uninstall {package} --engine {ENGINE}",
            quoted(&runner)
        )));
    }
    let coming = runner_home(dirs).join(format!("{package}.coming")); // (not shown)
    if is_new && engine == Engine::Droidloom {
        free_in_droidloom(&runner, &package, &coming, &signer, &mut going)?;
        write_whole(&coming, &signer)?;
    }
    let placed = ask(&runner, &["open", &path, "--engine", engine.name(), "--no-launch"], &mut going)
        .and_then(|done| done.map_err(|(_, said)| refused(&said)))
        .and_then(|_| write_start(dirs, &runner, &folder, engine, &package, &signer));
    if placed.is_err() && new {
        let _ = ask(&runner, &["uninstall", &package, "--engine", engine.name()], &mut || true);
        let _ = std::fs::remove_dir_all(&folder);
    }
    // (Got elsewhere after all: nothing is awaited from Google Play any more.)
    if placed.is_ok() && is_new {
        play::not_sent_for(dirs, &package);
    }
    // (Kept while the app may be there with nothing here that says so.)
    if placed.is_ok() || has_app(&runner, &package, engine) == Some(false) {
        let _ = std::fs::remove_file(coming);
    }
    placed
}

/// Write a small file so that it is there whole or not at all, also when the power goes.
fn write_whole(path: &Path, text: &str) -> Result<()> {
    let new = path.with_extension("new"); // (not shown)
    std::fs::write(&new, text)?;
    crumpet_fetch::library::on_disk(&new);
    Ok(std::fs::rename(&new, path)?)
}

/// Write what starts an app, and who signed it.
fn write_start(
    dirs: &Dirs,
    runner: &Path,
    folder: &Path,
    engine: Engine,
    package: &str,
    signer: &str,
) -> Result<PathBuf> {
    std::fs::create_dir_all(folder)?;
    write_whole(&folder.join("signer"), signer)?;
    // (Before what starts it: with that there, the app counts as installed.)
    match engine {
        Engine::ApkStarter => drop(std::fs::remove_file(folder.join("engine"))), // (not shown)
        Engine::Droidloom => write_whole(&folder.join("engine"), DROIDLOOM)?,    // (not shown)
    }
    let start = folder.join(RUN);
    let script = match engine {
        Engine::ApkStarter => start_in_apk_starter(dirs, runner, package),
        Engine::Droidloom => format!(
            "#!/bin/sh\n# Written by Crumpet Market.\nexec {} launch {package} --engine {DROIDLOOM}\n",
            quoted(runner)
        ),
    };
    std::fs::write(&start, script)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&start, std::fs::Permissions::from_mode(0o755))?;
    }
    Ok(start)
}

fn start_in_apk_starter(dirs: &Dirs, runner: &Path, package: &str) -> String {
    // Teacake starts it in whatever engine it finds. Only in its own is the app kept apart,
    // so without that one it is not started from here. (Teacake 0.1.1 and later check it
    // too, also from the entry they make in the app menu.)
    let own = |root: &PathBuf| format!("{}/*/{}/active", quoted(&root.join("app").join(FLATPAK.0)), FLATPAK.1);
    format!(
        "#!/bin/sh\n# Written by Crumpet Market.\n\
         command -v {ENGINE} >/dev/null && {{ echo 'Remove the other copy of APK Starter first.' >&2; exit 1; }}\n\
         for engine in {}; do\n    \
         [ -e \"$engine\" ] && exec {} launch {package} --engine {ENGINE}\n\
         done\n\
         echo \"Install this app again: Teacake's own APK Starter, which it runs in, is not here any more.\" >&2\nexit 1\n",
        dirs.flatpak_roots.iter().map(own).collect::<Vec<_>>().join(" "),
        quoted(runner)
    )
}

/// Who signed a file, by what Teacake says of it: the SHA-256 of each certificate. `None`:
/// it is not signed as Android wants it, or this Teacake (before 0.1.0) does not look.
fn signers_in(info: &serde_json::Value) -> Option<Vec<String>> {
    let signature = &info["signature"];
    let signers: Option<Vec<String>> =
        signature["signers"].as_array()?.iter().map(|signer| signer.as_str().map(str::to_string)).collect();
    let known = |signer: &String| signer.len() == 64 && signer.bytes().all(|b| b.is_ascii_hexdigit());
    signers.filter(|signers| signature["valid"] == true && !signers.is_empty() && signers.iter().all(known))
}

/// Is the app in `folder`, where there is one, signed as this newer copy is?
fn same_signer(folder: &Path, newer: &AndroidNeeds) -> Result<()> {
    use crumpet_fetch::fdroid::{signer_matches, SignerMatch};
    if !folder.join(RUN).is_file() {
        return Ok(());
    }
    let here = std::fs::read_to_string(folder.join("signer")).unwrap_or_default();
    match signer_matches(here.trim(), newer) {
        // (Not known: the copy that is here was installed from a list that did not say.)
        SignerMatch::Same => Ok(()),
        SignerMatch::NotKnown if here.trim().is_empty() => Ok(()),
        SignerMatch::Different | SignerMatch::NotKnown => {
            Err(Told::new(format!("Uninstall {NAME} first to install this version."))
                .plain("Uninstall this app first to install this version.")
                .detail("It isn't signed by whoever signed the copy you have, so it may not be from the same people. Uninstalling also deletes what you saved in the app.")
                .into())
        }
    }
}

/// A path as one word of a shell's.
fn quoted(path: &Path) -> String {
    format!("'{}'", path.display().to_string().replace('\'', "'\\''"))
}

/// Take the app started by `program` off this computer, with what was saved in it. Where
/// Teacake could not, it stays as it was, and can be removed another time.
pub(crate) fn remove(dirs: &Dirs, program: &Path) -> Result<()> {
    let folder = folder_of(dirs, program).ok_or_else(|| Error::NotFound(program.display().to_string()))?;
    let package = package_of(&folder).unwrap_or_default();
    // (Without any engine there is nothing left to ask: see `engine_is_gone`.)
    let engine = Engine::of(&folder);
    let gone = match engine {
        Engine::ApkStarter => {
            no_other_engine(dirs)?;
            engine_is_gone(dirs)
        }
        Engine::Droidloom => droidloom_is_gone(dirs),
    };
    if !gone {
        let runner = find_runner(dirs).ok_or_else(|| {
            Error::Unsupported("Teacake isn't on this computer any more, and only it can remove Android apps.".into())
        })?;
        let asked = ask(&runner, &["uninstall", &package, "--engine", engine.name()], &mut || true)?;
        // The app may have been gone already, removed without Crumpet. An older Teacake has no
        // word for that, so it is asked what is there. A later one that failed otherwise may
        // have left what was saved in it: then it can be tried again.
        if let Err((code, said)) = asked {
            let gone = code == "not_installed"
                || !takes_what_was_kept(&runner) && has_app(&runner, &package, engine) == Some(false);
            if !gone {
                return Err(Told::new(format!("{NAME} could not be removed."))
                    .plain("This could not be removed.")
                    .detail(format!("Teacake said: {said}"))
                    .into());
            }
        }
    }
    // Teacake takes its entry in the app menu away with the app, but not where the app was
    // gone already. (By this name only: an app of its other engine has another, which that
    // engine looks after.)
    let entry = dirs.menu.join(format!("{}.{package}.desktop", FLATPAK.0)); // (not shown)
    let mark = format!("X-Teacake-Package={package}"); // (not shown)
    if std::fs::read_to_string(&entry).is_ok_and(|text| text.lines().any(|line| line == mark)) {
        let _ = std::fs::remove_file(entry);
    }
    std::fs::remove_dir_all(folder)?;
    play::not_sent_for(dirs, &package);
    Ok(())
}

mod play;
mod renew;
pub use play::{
    before_microg, droidloom_is_here, games_here, get_from_play, google_play_here, kept_from_play, microg_here,
    not_from_elsewhere, set_up, start_in_droidloom, Came, MicroG, With,
};
pub use renew::{renew, Renewed};

#[cfg(all(test, target_os = "linux"))]
mod tests;
