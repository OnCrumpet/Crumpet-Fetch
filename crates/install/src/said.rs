//! The things installing and updating tell the person, each written once: a short
//! line, the rest for whoever asks, and what would put it right (see
//! `crumpet_fetch::told`). Kept together so that the same thing is said in the same
//! words wherever it happens.

use crumpet_fetch::error::Error;
use crumpet_fetch::platform::Os;
use crumpet_fetch::told::{Action, First, Told, NAME};

/// What sets Windows programs up on Linux is a Python program.
pub fn windows_needs_python() -> Error {
    needs(
        "Windows programs need Python 3.",
        "Python 3 is what sets them up here, and it isn't on this device.",
        crumpet_fetch::told::Helper::Python,
    )
}

/// The password was asked for and not given: the prompt was closed, or the system
/// said no. Nobody is blamed; the way on is to try again.
pub fn password_not_given() -> Error {
    Told::new(PASSWORD_NOT_GIVEN).action(Action::TryAgain).into()
}

pub const PASSWORD_NOT_GIVEN: &str = "Not installed: the password wasn't given.";

/// The same, where it was the system that was to be changed, not an app installed.
pub fn password_not_given_for_system() -> Error {
    Told::new("Nothing was changed: the password wasn't given.").action(Action::TryAgain).into()
}

/// The system's password prompt did not allow it (a wrong password, given more than
/// once, or the account may not do this).
pub fn password_refused_for_system() -> Error {
    Told::new("Nothing was changed: the password wasn't accepted.").action(Action::TryAgain).into()
}

/// There is nothing on this system to ask for the password with. (Seen on a Debian
/// image without `pkexec`: every install said the prompt "was closed or refused",
/// and no prompt had been shown.)
pub fn no_password_prompt() -> Error {
    Told::new("This system has no way to ask for your password.")
        .detail(
            "Installing and updating go through pkexec (from polkit) or sudo, and this system lets neither ask for your password.",
        )
        .action(Action::Install(crumpet_fetch::told::Helper::PasswordPrompt))
        .into()
}

/// Was a program not there to be run, by what the shell or the system said of it?
pub fn was_not_found(said: &str) -> bool {
    let small = said.to_lowercase();
    let (shell, system) = ("not found", "no such file"); // (not shown)
    small.contains(shell) || small.contains(system)
}

/// The system has updates waiting that must go in before one more package does.
pub fn update_first() -> Error {
    Told::new(format!("Update your system before installing {NAME}."))
        .plain("Update your system before installing this.")
        .detail(
            "This system already knows of newer packages than it has installed. Installing one app ahead of the rest can stop others from working, so Crumpet Market updates everything first.",
        )
        .action(Action::UpdateSystem)
        .into()
}

/// The system's updates do not fit on the disk.
pub fn no_room_for_updates() -> Error {
    Told::new("Free some room to install the updates.")
        .detail("There is not enough room left on this device.")
        .action(Action::FreeRoom)
        .into()
}

/// Two packages want the same file, or will not go together: found before anything
/// was changed. `line` is the tool's own.
pub fn conflict(tool: &str, line: &str) -> Error {
    let detail = match line.is_empty() {
        true => format!("{tool} found two packages that cannot be installed together. Nothing was changed."),
        false => format!("{tool} said: {line} Nothing was changed."),
    };
    Told::new("A package conflict stopped the update.").detail(detail).action(Action::None).with_log().into()
}

/// An update stopped, and its tool said why (`cause`, its own words).
pub fn update_stopped(tool: &str, cause: &str) -> Error {
    Told::new("The update stopped.").detail(format!("{tool} said: {cause}")).action(Action::TryAgain).with_log().into()
}

/// The updates were downloaded, and the room to install them went meanwhile (on the
/// disk the system starts from, where `boot`): nothing was replaced yet, or (`part`)
/// only what came before the kernels' turn.
pub fn room_went(boot: bool, free: u64, least: u64, part: bool) -> Error {
    let disk = match boot {
        true => format!("The disk the system starts from now has {free} MB free, and {least} MB is wanted."),
        false => format!("The system disk now has {free} MB free, and {least} MB is wanted."),
    };
    // (Some of it already in: the kernels wait, each kept whole until its turn.)
    let detail = match part {
        true => format!("{disk} Some of the updates are installed, and the kernels still waiting are kept as they were. Free some room, then update again to finish."),
        false => format!("{disk} The updates were downloaded, and nothing was changed yet. Free some room, then update again: what was downloaded is kept."),
    };
    Told::new("Free some room to finish updating.").detail(detail).action(Action::FreeRoom).with_log().into()
}

/// The tool that was to install it ended with an error. What it said last is for
/// "More info"; all of it is in the log.
/// Words in what a tool prints that mean this device could not reach the internet
/// (flatpak's "Could not resolve hostname", apt's "Temporary failure resolving",
/// curl's and snapd's).
const OFFLINE: [&str; 7] = [
    "could not resolve host",               // (not shown)
    "couldn't resolve host",                // (not shown)
    "temporary failure resolving",          // (not shown)
    "temporary failure in name resolution", // (not shown)
    "network is unreachable",               // (not shown)
    "no route to host",                     // (not shown)
    "name or service not known",            // (not shown)
];

/// Did the tool fail for want of the internet, by what it printed?
pub fn sounds_offline(said: &str) -> bool {
    let said = said.to_lowercase();
    OFFLINE.iter().any(|words| said.contains(words))
}

/// The device is not on the internet: said as that, whatever tool found it out,
/// with the tool's own words behind More info.
pub fn offline(tool: &str, last_line: &str) -> Error {
    Told::new(crumpet_fetch::told::NO_INTERNET)
        .detail(format!("Connect this device to the internet, then try again. {tool} said: {last_line}"))
        .action(Action::TryAgain)
        .with_log()
        .into()
}

/// A kernel's files are missing from where the computer starts it (Arch, after an
/// update that stopped): it may not start. Repair puts them back.
/// Repair was asked for on a disk too full for it: nothing was changed. (A repair on a
/// full disk reinstalled a healthy kernel and left its modules broken.)
pub fn disk_full_for_repair() -> Error {
    Told::new("The disk is full. Free some room, then Repair.")
        .detail("Repair needs 512 MB free on the system's disk, and 150 MB on a /boot of its own. Nothing was changed.")
        .action(Action::FreeRoom)
        .into()
}

/// (The way back, the second kernel to start from, is said beside it on the
/// system's page: `os::Check::way_back`.)
pub fn kernel_files_missing() -> Error {
    Told::new("Your computer may not start: the system's kernel files are missing.")
        .detail("An update stopped after taking the kernel's files away and before putting them back. Repair installs the kernel again and builds its start-up image. Keep the computer on until it has finished.")
        .action(Action::Repair)
        .with_log()
        .into()
}

/// Repair on Arch did all the rest, and these packages (names and versions) still miss
/// files or have damaged ones: no archive of the version they are at was to be had.
pub fn not_put_back(packages: &str) -> Error {
    Told::new("Repaired, except for some packages.")
        .detail(format!("These lost some of their files, and their version could not be found to put them back: {packages}. Install them again from where they came from, or, where pacman's settings hold them back, let them be updated."))
        .with_log()
        .into()
}

/// Repair stopped, with what the tool itself gave as the reason.
pub fn repair_stopped(tool: &str, cause: &str) -> Error {
    Told::new("The repair could not finish.")
        .detail(format!("{tool} said: {cause}"))
        .action(Action::Repair)
        .with_log()
        .into()
}

/// An update stopped part way through changing the system: Repair finishes it.
pub fn stopped_partway(cause: &str) -> Error {
    let detail = match cause.is_empty() {
        true => "Repair finishes it, and installs again whatever lost its files.".to_string(),
        false => format!("What stopped it: {cause} Repair finishes it, and installs again whatever lost its files."),
    };
    Told::new("The update stopped partway.").detail(detail).action(Action::Repair).with_log().into()
}

/// An earlier update was cut off part way, and has to be finished first: Repair does.
pub fn cut_off() -> Error {
    Told::new("An earlier update did not finish.")
        .detail("It has to be finished before anything else is installed or updated. Repair finishes it.")
        .action(Action::Repair)
        .into()
}

/// An update stopped part way and left `count` packages half set up: said, with what
/// stopped it (`cause`, apt's own line), and Repair.
pub fn left_half_installed(count: usize, cause: &str) -> Error {
    let summary = match count {
        1 => "1 update was left half-installed.".to_string(),
        n => format!("{n} updates were left half-installed."),
    };
    let detail = match cause.is_empty() {
        true => "Repair finishes what can be finished.".to_string(),
        false => format!("What stopped it: {cause} Repair finishes what can be finished."),
    };
    Told::new(summary).detail(detail).action(Action::Repair).with_log().into()
}

/// A software source the system's updates come from could not be read, and stops
/// them all: named, with the way to switch it off (`off`, what
/// `os::switch_off_source` takes, where the entry's file was found).
pub fn broken_source(named: &str, off: Option<&str>) -> Error {
    let told = Told::new("A software source could not be read, and stops every update.")
        .detail(format!("The source: {named}. It may have moved or ended. Switch it off to update the rest."))
        .with_log();
    match off {
        Some(off) => told.action(Action::SwitchOffSource(off.to_string())).into(),
        None => told.into(),
    }
}

/// The system's own software source could not be read: never one to switch off.
pub fn system_source_unread(named: &str) -> Error {
    Told::new("The system's own software source could not be read.")
        .detail(format!("The source: {named}. Its server may be busy: try again later. If it stays like this for days, this release of the system may have ended."))
        .action(Action::TryAgain)
        .with_log()
        .into()
}

/// The lists of updates were asked for again, and all or some of them did not come.
pub fn lists_not_fetched() -> Error {
    Told::new("The list of updates could not be fetched.")
        .detail("Some or all of the software sources could not be reached, so there may be updates that are not shown. Check the connection, then try again.")
        .action(Action::TryAgain)
        .with_log()
        .into()
}

/// Windows asked for permission to install it (its own prompt), and it was not given.
pub fn permission_not_given() -> Error {
    Told::new("Not installed: Windows' permission wasn't given.")
        .detail("Windows asked whether to allow the install, and it was not allowed. Try again, and say yes when Windows asks.")
        .action(Action::TryAgain)
        .into()
}

pub fn not_installed(tool: &str, last_line: &str) -> Error {
    Told::new(format!("{NAME} could not be installed."))
        .plain("This could not be installed.")
        .detail(format!("{tool} said: {last_line}"))
        .action(Action::TryAgain)
        .with_log()
        .into()
}

/// The system itself ended what was installing it, before it could say a word: on Linux
/// that is what happens to a program when memory runs out. (Not certain, so not said as if
/// it were: anyone with the right to can end a program so.)
pub fn ended_by_the_system(tool: &str) -> Error {
    Told::new(format!("{NAME} could not be installed."))
        .plain("This could not be installed.")
        .detail(format!(
            "The system ended {tool} before it had finished. That usually means memory ran out: close other apps, then try again."
        ))
        .action(Action::TryAgain)
        .with_log()
        .into()
}

/// Did the system end this program outright (SIGKILL)?
pub fn was_killed(status: &std::process::ExitStatus) -> bool {
    #[cfg(unix)]
    {
        std::os::unix::process::ExitStatusExt::signal(status) == Some(libc::SIGKILL)
    }
    #[cfg(not(unix))]
    {
        let _ = status;
        false
    }
}

/// A game from GOG can only be fetched by the account that owns it.
pub fn sign_in_to_gog() -> Error {
    use crumpet_fetch::told::Account;
    Told::new("Sign in to GOG to install this game.")
        .detail("GOG gives the installer only to the account that owns the game.")
        .action(Action::SignIn(Account::Gog))
        .into()
}

/// GOG has forgotten the sign-in that was kept.
pub fn sign_in_to_gog_again() -> Error {
    use crumpet_fetch::told::Account;
    Told::new("Sign in to GOG again.")
        .detail("GOG no longer knows this sign-in.")
        .action(Action::SignIn(Account::Gog))
        .into()
}

/// A game from Epic can only be fetched by the account that owns it.
pub fn sign_in_to_epic() -> Error {
    use crumpet_fetch::told::Account;
    Told::new("Sign in to Epic to install this game.")
        .detail("Epic gives the game only to the account that owns it.")
        .action(Action::SignIn(Account::Epic))
        .into()
}

/// itch.io gives a game's files to other programs only for somebody who signed in, a free
/// one's too.
pub fn sign_in_to_itch() -> Error {
    use crumpet_fetch::told::Account;
    Told::new("Sign in to itch.io to install this game.")
        .detail(
            "itch.io gives a game's files only to somebody who is signed in. You can also get it on its page there.",
        )
        .action(Action::SignIn(Account::Itch))
        .into()
}

/// A game whose files are about to be replaced is running, or something has its folder open.
pub fn close_the_game_first() -> Error {
    Told::new("Close the game first, then try again.")
        .detail("Or something else has its folder open.")
        .action(Action::TryAgain)
        .into()
}

/// What came of a newer version has nothing in it that could be started, and an older one
/// that can be is here.
pub fn nothing_starts_it() -> Error {
    Told::new("Nothing in the new version starts the game, so the one you have stays.").into()
}

/// Epic no longer takes the sign-in that was kept.
pub fn sign_in_to_epic_again() -> Error {
    use crumpet_fetch::told::Account;
    Told::new("Sign in to Epic again.")
        .detail("Epic no longer knows this sign-in.")
        .action(Action::SignIn(Account::Epic))
        .into()
}

/// A game is played through its maker's launcher, which is not on the device. `page` is
/// what the launcher is installed as from here: a client puts it in and goes on.
pub fn needs_launcher(launcher: &str, page: Option<crumpet_fetch::model::AppId>) -> Error {
    let first =
        page.map(|id| Action::InstallFirst(First { name: launcher.to_string(), any: vec![id], ..First::default() }));
    Told::new(format!("{NAME} needs {launcher}."))
        .plain(format!("This game needs {launcher}."))
        .detail(format!("{launcher} installs this game and runs it, and it isn't on this device."))
        .action(first.unwrap_or(Action::None))
        .into()
}

/// Another of Crumpet's apps is downloading a game from Epic: one at a time can.
pub fn epic_is_busy() -> Error {
    Told::new("Another game from Epic is being downloaded.")
        .detail("Only one at a time can be. Try again when it is done.")
        .action(Action::TryAgain)
        .into()
}

/// The game is larger than what is left on the disk.
pub fn no_room_for_game() -> Error {
    Told::new(format!("{NAME} could not be installed."))
        .plain("This could not be installed.")
        .detail("There is not enough room left on this device.")
        .action(Action::FreeRoom)
        .into()
}

/// The same game is being downloaded, by this app or another of Crumpet's.
pub fn already_downloading() -> Error {
    Told::new("This game is already being downloaded.")
        .detail("Try again when it is done.")
        .action(Action::TryAgain)
        .into()
}

/// The same app is being installed by another of Crumpet's apps.
pub fn already_installing() -> Error {
    Told::new("This is already being installed.").detail("Try again when it is done.").action(Action::TryAgain).into()
}

/// It is to be taken off, and a Crumpet app is at it: what that puts in would be in no library.
pub fn busy_with_it() -> Error {
    Told::new("This is being installed, updated or removed right now.")
        .detail("Try again when it is done.")
        .action(Action::TryAgain)
        .into()
}

/// Extra content, and the game it goes into is not on the device. `game` is that game,
/// where it is known which: a client puts it in and goes on.
pub fn needs_game(game: Option<(crumpet_fetch::model::AppId, &str)>) -> Error {
    let first = game.map(|(id, build)| {
        Action::InstallFirst(First { name: String::new(), any: vec![id], build: build.to_string() })
    });
    Told::new(format!("{NAME} needs its game."))
        .plain("This needs its game.")
        .detail("This is extra content for a game that isn't installed here.")
        .action(first.unwrap_or(Action::None))
        .into()
}

/// Extra content made for the game's other build: that one would take the place of the
/// build that is here.
pub fn for_the_other_build(windows: bool) -> Error {
    Told::new(match windows {
        true => "This is for the game's Windows version, and its Linux version is installed here.",
        false => "This is for the game's Linux version, and its Windows version is installed here.",
    })
    .into()
}

/// Something this needs is not on the device, and can be put there.
pub fn needs(summary: &str, detail: &str, helper: crumpet_fetch::told::Helper) -> Error {
    Told::new(summary).detail(detail).action(Action::Install(helper)).into()
}

/// An AI model that would not be removed: Windows keeps a file that a program has open.
pub fn model_stays(name: &str) -> Told {
    Told::new(format!("{name} could not be removed. It is still here."))
        .detail("Jan may be using it. Close Jan and try again.")
        .action(Action::TryAgain)
}

/// The app that runs AI models is not on the device.
pub fn no_jan() -> Error {
    let os = match std::env::consts::OS {
        "windows" => Os::Windows,
        "macos" => Os::MacOs,
        _ => Os::Linux,
    };
    runs_in(crate::needs::jan(os))
}

/// The same on an Android, found out as the model was handed to it.
pub fn no_pocketpal() -> Error {
    runs_in(crate::needs::pocketpal())
}

fn runs_in(app: First) -> Error {
    Told::new(format!("This needs {}, which runs AI models.", app.name))
        .detail(format!("{} is free and open source. The model runs in it, on this device.", app.name))
        .action(Action::InstallFirst(app))
        .into()
}

/// A downloaded Flatpak file goes by the name of an app the device has from somewhere
/// else (`there`, `id` to Flatpak), and would take its place.
pub fn would_replace(id: &str, there: &str) -> Error {
    Told::new(format!("{NAME} was not installed, because it would take the place of the {there} already on this device."))
        .plain(format!("This was not installed, because it would take the place of the {there} already on this device."))
        .detail(format!(
            "The file goes by the name {id}, and so does the {there} you have. Press Install on the app's page to decide which one you want."
        ))
        .action(Action::AllowReplacing { id: id.to_string(), there: there.to_string() })
        .into()
}

/// The same, where Flatpak itself will not put one over the other.
pub fn uninstall_first(there: &str) -> Error {
    Told::new(format!("Uninstall {there} first to install {NAME}."))
        .plain(format!("Uninstall {there} first to install this."))
        .detail(format!("{there} comes from a source that signs its apps, and Flatpak does not replace it with a file that source did not sign."))
        .into()
}

/// A downloaded Flatpak file that holds no app but something apps run on.
pub fn not_an_app(reference: &str) -> Error {
    Told::new("This Flatpak file is not an app, so it was not installed.")
        .detail(format!("It holds {reference}, a part that other Flatpak apps run on. A downloaded file could change all of those apps, so Crumpet Market installs such parts only from the sources set up on this device."))
        .into()
}

/// The person's own Flatpak sources have one called `remote` that is not the real one.
pub fn not_the_real_source(name: &str, remote: &str, address: &str) -> Error {
    let command = format!("flatpak remote-delete --user {remote}"); // (not shown)
    Told::new(format!("The source called {name} in Flatpak is not {name}'s own."))
        .detail(format!(
            "It gets its apps from {address}, so Crumpet Market does not install from it. To remove it, run this in a terminal, then try again: {command}"
        ))
        .into()
}

/// The tool that takes an app off ended well, and the app is still there.
pub fn still_there() -> Error {
    Told::new(format!("{NAME} is still on this device")).into()
}

/// Some of an app's files could not be taken off the disk: it is in the library still, to be
/// tried again.
pub fn files_stay() -> Error {
    Told::new(format!("{NAME} could not be uninstalled."))
        .plain("This could not be uninstalled.")
        .detail("Some of its files could not be removed. If it is open, close it and try again.")
        .action(Action::TryAgain)
        .into()
}

/// Its own tool has nothing to take off, and Windows still lists it as installed.
pub fn still_installed() -> Error {
    Told::new(format!("{NAME} is still installed. Uninstall it in Windows' Settings, under Apps.")).into()
}

/// The tool that takes an app off ended well, and did not answer whether the app went.
pub fn not_known_to_be_gone() -> Error {
    Told::new(format!("It is not known whether {NAME} is gone. Try again.")).into()
}

/// The same error, where what was being done was taking an app off the device:
/// the tools are run the same way, and "not installed" would be the wrong word.
pub fn for_removal(error: Error) -> Error {
    match error {
        Error::Told(mut told) => {
            if told.summary == PASSWORD_NOT_GIVEN {
                told.summary = "Not uninstalled: the password wasn't given.".to_string();
            } else if told.summary == format!("{NAME} could not be installed.") {
                told.summary = format!("{NAME} could not be uninstalled.");
                told.plain = "This could not be uninstalled.".to_string();
            }
            Error::Told(told)
        }
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_is_a_short_line_with_the_rest_under_it() {
        let told = |error: Error| error.told("Harbor");
        let first = told(update_first());
        assert_eq!(first.summary, "Update your system before installing Harbor.");
        assert_eq!(first.action, Action::UpdateSystem);
        assert!(first.detail.contains("newer packages"));
        let failed = told(not_installed("pacman", "error: target not found"));
        assert_eq!(failed.summary, "Harbor could not be installed.");
        assert_eq!(failed.detail, "pacman said: error: target not found");
        assert!(failed.log && failed.action == Action::TryAgain);
        // The technical words are under "More info", never in the line.
        let prompt = told(no_password_prompt());
        assert_eq!(prompt.summary, "This system has no way to ask for your password.");
        assert!(!prompt.summary.contains("pkexec") && prompt.detail.contains("pkexec"));
        // Where the name is not known, a sentence of its own, never a stand-in word
        // in the name's place.
        assert_eq!(update_first().to_string(), "Update your system before installing this.");
        assert_eq!(not_installed("pacman", "why").to_string(), "This could not be installed.");
        assert_eq!(told(password_not_given()).action, Action::TryAgain);
        assert!(was_not_found("sh: 1: pkexec: not found") && !was_not_found("Request dismissed"));
        // Taking an app off the device says so, not "installed".
        assert_eq!(told(for_removal(not_installed("pacman", "why"))).summary, "Harbor could not be uninstalled.");
        assert_eq!(told(for_removal(password_not_given())).summary, "Not uninstalled: the password wasn't given.");
    }

    #[test]
    fn a_tool_that_could_not_reach_the_internet_is_said_to_be_offline() {
        let flatpak = "error: Unable to load summary from remote flathub: While fetching https://dl.flathub.org/repo/summary.idx: [6] Could not resolve hostname";
        assert!(sounds_offline(flatpak));
        assert!(sounds_offline("E: Temporary failure resolving 'archive.ubuntu.com'"));
        assert!(!sounds_offline("error: No remote refs found for 'tv.kodi.Kodi'"));
        let told = offline("Flatpak", flatpak).told("Kodi");
        assert_eq!(told.summary, "No internet connection.");
        assert!(told.detail.contains("Could not resolve hostname"));
    }
}
