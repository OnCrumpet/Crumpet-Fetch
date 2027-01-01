//! Handing Steam a `steam://` address, waiting for it to be ready where it was not
//! running (see `open_with_system`).

use crumpet_fetch::error::{Error, Result};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// The Steams that are waited for, each by the folders of its signs.
static WAITING: Mutex<Vec<Vec<PathBuf>>> = Mutex::new(Vec::new());

fn waited_for() -> std::sync::MutexGuard<'static, Vec<Vec<PathBuf>>> {
    WAITING.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Is Steam being waited for, to hand it an address once it is ready?
pub fn waiting() -> bool {
    !waited_for().is_empty()
}

/// Where Steam keeps its signs: its own folder, the Flatpak's, and the Snap's.
pub fn homes() -> Vec<PathBuf> {
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else { return Vec::new() };
    homes_in(&home)
}

/// (The Snap gives Steam a home of its own. Its process numbers are the system's, as those of
/// Steam's own program are, but not the Flatpak's.) [The Snap's is by where it keeps its games
/// (`source::steam::roots`); it was not run.]
fn homes_in(home: &Path) -> Vec<PathBuf> {
    ["", ".var/app/com.valvesoftware.Steam", "snap/steam/common"].map(|own| home.join(own).join(".steam")).to_vec()
    // (not shown)
}

/// Is Steam running and ready to be handed an address, by its signs in one of
/// `homes`: its pipe is there, and its pid file names a live process (or, for the
/// Flatpak, whose process numbers are its own, was written since `since`).
pub fn ready_in(homes: &[PathBuf], since: Option<std::time::SystemTime>) -> bool {
    homes.iter().any(|home| {
        let (pid, pipe) = (home.join("steam.pid"), home.join("steam.pipe"));
        if !pipe.exists() {
            return false;
        }
        let Ok(said) = std::fs::read_to_string(&pid) else { return false };
        let flatpak = home.to_string_lossy().contains("/.var/app/");
        let fresh = since.is_none_or(|since| {
            std::fs::metadata(&pid).and_then(|m| m.modified()).is_ok_and(|written| written >= since)
        });
        match (flatpak, said.trim().parse::<u32>()) {
            (true, Ok(_)) => fresh,
            (false, Ok(number)) => alive(number),
            _ => false,
        }
    })
}

#[cfg(target_os = "linux")]
fn alive(pid: u32) -> bool {
    Path::new(&format!("/proc/{pid}")).exists()
}

// [Elsewhere not tried: taken as running, as before.]
#[cfg(not(target_os = "linux"))]
fn alive(_: u32) -> bool {
    true
}

/// The Flathub build of Steam.
const FLATPAK_ID: &str = "com.valvesoftware.Steam"; // (not shown)

/// Where nothing here can take a `steam://` address.
fn not_here() -> Error {
    use crumpet_fetch::told::{Action, Helper, Told};
    Told::new("This needs Steam.")
        .detail("Steam isn't installed as a program or as a Flatpak, and nothing on this computer opens Steam links.")
        .action(Action::Install(Helper::Steam))
        .into()
}

/// Where it was started and ended at once with an error. (Steam is here: the way
/// on is to try again, not to install it.)
fn stopped() -> Error {
    use crumpet_fetch::told::{Action, Told};
    Told::new("Steam didn't start.")
        .detail("It stopped straight away. Start Steam yourself, then try again.")
        .action(Action::TryAgain)
        .with_log()
        .into()
}

/// What there is on this computer to hand a `steam://` address to.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SteamHere {
    /// Steam's own program: `steam` on the PATH, as a system's package, Valve's own
    /// installer or the Snap put it.
    pub program: Option<PathBuf>,
    /// The Flathub build, installed for everyone or for the person alone.
    pub flatpak: bool,
    /// What the desktop names as the opener of `steam://` addresses, if anything.
    pub handler: Option<String>,
}

/// How to hand `address` to Steam: to its own program, else to the Flatpak, else to
/// the desktop's opener, but only where the desktop names something that opens
/// `steam://`. With no such handler the opener takes the address for a file, and KDE
/// shows its own error ("Could not read file steam://install/…") while the store
/// would have said that Steam had it: so `None` then, and the store says what to do.
pub fn command_for(here: &SteamHere, address: &str) -> Option<(PathBuf, Vec<String>)> {
    if let Some(program) = &here.program {
        return Some((program.clone(), vec![address.to_string()]));
    }
    if here.flatpak {
        return Some((PathBuf::from("flatpak"), vec!["run".into(), FLATPAK_ID.into(), address.to_string()]));
    }
    here.handler.as_ref().map(|_| (PathBuf::from("xdg-open"), vec![address.to_string()]))
}

/// Is Steam on this computer, by what can start it: its own program, or its
/// Flatpak (by the same rule as [`command_for`]). Not by a folder: Proton, fetched to
/// run a Windows program, makes one of Steam's name, and a Steam installed but not
/// yet started has none.
pub fn installed() -> bool {
    crumpet_fetch::source::steam::installed_here(crumpet_fetch::platform::Os::Linux)
}

/// What is here, looked up now.
pub fn here() -> SteamHere {
    SteamHere { program: steam_program(), flatpak: flatpak_steam(), handler: handler() }
}

/// Hand an address to whichever Steam is here (see [`command_for`]). Elsewhere than
/// Linux, Steam's installer registers `steam://` with the system, which opens it.
/// [The Linux choice tested as a rule; started for real only with stand-in programs:
/// there is no Steam on the machine this was written on.]
pub fn open_in_steam(address: &Path) -> Result<()> {
    if !cfg!(target_os = "linux") {
        return super::system_open(address);
    }
    let text = address.to_string_lossy();
    let (program, args) = command_for(&here(), &text).ok_or_else(not_here)?;
    start(&program, &args, Duration::from_millis(2500))
}

/// Where what Steam says as it is started is written, for when it does not come up.
/// The client says where (a file of its own, among its logs: see `keep_start_output`);
/// said nowhere, nothing is kept.
static START_OUTPUT: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);

/// Keep what Steam prints as it is started in `file` (written over at each start),
/// for the client to read when a start fails, and to put with its own logs.
pub fn keep_start_output(file: PathBuf) {
    *START_OUTPUT.lock().unwrap_or_else(|e| e.into_inner()) = Some(file);
}

/// The file of the last start's output, where one is kept.
pub fn start_output() -> Option<PathBuf> {
    START_OUTPUT.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Start `program`, and say whether it took: one that could not be started, or that
/// ends within `watch` with an error (a Flatpak that is not there after all, a Steam
/// that cannot open a window), did not. One still running after `watch`, or done
/// well (Steam passing the address on to the Steam that is already running), did.
/// What it prints goes to the file the client named ([`keep_start_output`]), where
/// it named one: a start that failed says why there.
fn start(program: &Path, args: &[String], watch: Duration) -> Result<()> {
    let out = |file: &std::fs::File| file.try_clone().map_or_else(|_| std::process::Stdio::null(), Into::into);
    let kept = start_output().and_then(|path| {
        let _ = path.parent().map(std::fs::create_dir_all);
        std::fs::File::create(path).ok()
    });
    let (stdout, stderr) = match kept {
        Some(file) => (out(&file), out(&file)),
        None => (std::process::Stdio::null(), std::process::Stdio::null()),
    };
    // (Steam starts the games: they get the graphics cache back too.)
    let mut child = super::cache_back(&mut std::process::Command::new(program))
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(stdout)
        .stderr(stderr)
        .spawn()
        .map_err(|_| stopped())?;
    let began = Instant::now();
    while began.elapsed() < watch {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Ok(()),
            Ok(Some(_)) | Err(_) => return Err(stopped()),
            Ok(None) => std::thread::sleep(Duration::from_millis(25)),
        }
    }
    Ok(())
}

/// Steam's own program, on the PATH or where Debian and the Snap put it.
fn steam_program() -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .chain([PathBuf::from("/usr/games"), PathBuf::from("/snap/bin")])
        .map(|folder| folder.join("steam"))
        .find(|program| program.is_file())
}

/// What the desktop names as the opener of `steam://`, if anything.
fn handler() -> Option<String> {
    std::process::Command::new("xdg-mime")
        .args(["query", "default", "x-scheme-handler/steam"])
        .output()
        .ok()
        .map(|said| String::from_utf8_lossy(&said.stdout).trim().to_string())
        .filter(|name| !name.is_empty())
}

/// Is Steam here as the Flatpak?
fn flatpak_steam() -> bool {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    [home.join(".local/share/flatpak/app").join(FLATPAK_ID), Path::new("/var/lib/flatpak/app").join(FLATPAK_ID)]
        .iter()
        .any(|place| place.is_dir())
}

/// Wait until Steam is ready, looking every `step`, for at most `longest`.
pub fn wait_ready(homes: &[PathBuf], since: Option<std::time::SystemTime>, step: Duration, longest: Duration) -> bool {
    let began = Instant::now();
    while began.elapsed() < longest {
        if ready_in(homes, since) {
            return true;
        }
        std::thread::sleep(step);
    }
    false
}

/// Hand `address` to Steam: at once where it is running; else start it with the
/// address, wait for it to be ready (a minute and a half at most), and hand it over
/// again, without keeping the caller waiting.
pub fn hand_over(address: &str, open: &(dyn Fn(&Path) -> Result<()> + Sync)) -> Result<()> {
    let again = address.to_string();
    ask_and_ask_again(homes(), &|| open(Path::new(address)), move || open_in_steam(Path::new(&again)))
}

/// The same for the Steam from Flathub asked by its own name, where another Steam is here
/// that would get the address otherwise (`crumpet_fetch::elsewhere::start`). `homes` are
/// the folders of that one's signs: that the other is running says nothing.
pub(super) fn hand_to_flatpak(homes: Vec<PathBuf>, program: &Path, args: &[String]) -> Result<()> {
    let (program, args) = (program.to_path_buf(), args.to_vec());
    let ask = move || start(&program, &args, Duration::from_millis(2500));
    ask_and_ask_again(homes, &ask.clone(), ask)
}

/// Is this the Steam from Flathub, asked by its name for an address?
pub(super) fn asks_flatpak(args: &[String]) -> bool {
    matches!(args, [run, id, address] if run == "run" && id == FLATPAK_ID && address.starts_with("steam://"))
}

/// Where the Steam from Flathub keeps its signs.
pub(super) fn flatpak_home() -> Vec<PathBuf> {
    homes().into_iter().filter(|home| home.to_string_lossy().contains("/.var/app/")).collect()
}

/// How often a Steam that is starting is looked at, and how long after its signs came it is
/// asked again: its window is up a moment after its pipe. (Tests do not wait so long.)
const PAUSES: (Duration, Duration) = match cfg!(test) {
    true => (Duration::from_millis(10), Duration::from_millis(10)),
    false => (Duration::from_secs(1), Duration::from_secs(3)),
};

/// What [`hand_over`] does: ask, and where that Steam was not running, ask again once it is.
fn ask_and_ask_again(
    homes: Vec<PathBuf>,
    ask: &dyn Fn() -> Result<()>,
    again: impl Fn() -> Result<()> + Send + 'static,
) -> Result<()> {
    let unknown = homes.iter().all(|home| !home.exists());
    if !cfg!(target_os = "linux") || unknown || ready_in(&homes, None) {
        return ask();
    }
    let since = std::time::SystemTime::now();
    ask()?;
    // (Another Steam that is starting is no reason not to wait for this one.)
    {
        let mut waited_for = waited_for();
        if waited_for.contains(&homes) {
            return Ok(());
        }
        waited_for.push(homes.clone());
    }
    std::thread::spawn(move || {
        if wait_ready(&homes, Some(since), PAUSES.0, Duration::from_secs(90)) {
            std::thread::sleep(PAUSES.1);
            let _ = again();
        }
        waited_for().retain(|others| *others != homes);
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Steam's own program first, then the Flatpak, then the desktop's opener, and the
    /// opener only where the desktop names a handler: never the opener with none,
    /// which is what put KDE's "Could not read file steam://install/…" on a TV.
    #[test]
    fn steam_is_handed_its_address_the_way_it_is_installed() {
        let address = "steam://install/2694490";
        let native = SteamHere { program: Some(PathBuf::from("/usr/bin/steam")), ..SteamHere::default() };
        assert_eq!(command_for(&native, address), Some((PathBuf::from("/usr/bin/steam"), vec![address.to_string()])));
        let both = SteamHere { flatpak: true, handler: Some("steam.desktop".into()), ..native.clone() };
        assert_eq!(command_for(&both, address).unwrap().0, PathBuf::from("/usr/bin/steam"), "its own program first");
        let flatpak = SteamHere { flatpak: true, ..SteamHere::default() };
        assert_eq!(
            command_for(&flatpak, address),
            Some((PathBuf::from("flatpak"), vec!["run".into(), "com.valvesoftware.Steam".into(), address.into()]))
        );
        let registered = SteamHere { handler: Some("steam.desktop".into()), ..SteamHere::default() };
        assert_eq!(command_for(&registered, address), Some((PathBuf::from("xdg-open"), vec![address.to_string()])));
        assert_eq!(command_for(&SteamHere::default(), address), None, "nothing here: the opener is not asked");
    }

    /// Only a start that took is said to have: not one that could not be started, nor
    /// one that ended at once with an error.
    #[cfg(unix)]
    #[test]
    fn a_hand_over_counts_only_when_steam_took_it() {
        let watch = Duration::from_millis(400);
        assert!(start(Path::new("true"), &[], watch).is_ok(), "passed on to a Steam already running");
        assert!(start(Path::new("sh"), &["-c".into(), "sleep 2".into()], watch).is_ok(), "still starting");
        let ended = start(Path::new("false"), &[], watch).unwrap_err().told("Harbor");
        assert_eq!(ended.summary, "Steam didn't start.");
        assert!(ended.detail.contains("stopped straight away") && ended.log, "{ended:?}");
        // (Steam is there: trying again is the way on, not installing it.)
        assert_eq!(ended.action, crumpet_fetch::told::Action::TryAgain);
        let missing = start(Path::new("/nowhere/steam"), &[], watch).unwrap_err().to_string();
        assert_eq!(missing, "Steam didn't start.");
    }

    /// Without them a Steam from Snap that is starting was not waited for, nor asked again.
    #[test]
    fn the_signs_of_a_steam_from_snap_are_known() {
        let root = std::env::temp_dir().join(format!("crumpet-snap-signs-{}", std::process::id()));
        let snap = root.join("snap/steam/common/.steam");
        std::fs::create_dir_all(&snap).unwrap();
        let homes = homes_in(&root);
        assert_eq!(homes[0], root.join(".steam"));
        assert!(!ready_in(&homes, None), "still starting");
        std::fs::write(snap.join("steam.pid"), std::process::id().to_string()).unwrap();
        std::fs::write(snap.join("steam.pipe"), "").unwrap();
        assert!(ready_in(&homes, None));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn steam_is_ready_when_its_pid_is_alive_and_its_pipe_is_there() {
        let root = std::env::temp_dir().join(format!("crumpet-steam-signs-{}", std::process::id()));
        let (native, flatpak) = (root.join(".steam"), root.join(".var/app/com.valvesoftware.Steam/.steam"));
        std::fs::create_dir_all(&native).unwrap();
        std::fs::create_dir_all(&flatpak).unwrap();
        let homes = [native.clone(), flatpak.clone()];
        assert!(!ready_in(&homes, None), "nothing there");
        std::fs::write(native.join("steam.pid"), std::process::id().to_string()).unwrap();
        assert!(!ready_in(&homes, None), "no pipe yet: still starting");
        std::fs::write(native.join("steam.pipe"), "").unwrap();
        assert!(ready_in(&homes, None));
        // A pid file left by a Steam that has ended.
        std::fs::write(native.join("steam.pid"), "4194999").unwrap();
        #[cfg(target_os = "linux")]
        assert!(!ready_in(&homes, None), "not alive");
        // The Flatpak's: written since the address was handed over.
        let since = std::time::SystemTime::now() - Duration::from_secs(5);
        std::fs::write(flatpak.join("steam.pid"), "2").unwrap();
        std::fs::write(flatpak.join("steam.pipe"), "").unwrap();
        assert!(ready_in(&homes, Some(since)));
        let later = std::time::SystemTime::now() + Duration::from_secs(60);
        #[cfg(target_os = "linux")]
        assert!(!ready_in(&homes, Some(later)), "an old pid file is no sign");
        // Waiting ends when the signs come, and gives up when they do not.
        assert!(wait_ready(&homes, Some(since), Duration::from_millis(10), Duration::from_millis(100)));
        std::fs::remove_file(flatpak.join("steam.pipe")).unwrap();
        #[cfg(target_os = "linux")]
        assert!(!wait_ready(&homes, Some(since), Duration::from_millis(10), Duration::from_millis(60)));
        let _ = std::fs::remove_dir_all(&root);
    }
}
