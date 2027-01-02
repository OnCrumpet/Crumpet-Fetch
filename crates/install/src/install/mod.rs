//! What "install" means for a given file on a given machine.
//!
//! [`plan`] is pure: it describes the steps, so the UI can show them before anything is
//! downloaded. [`execute`] carries the plan out.
//!
//! The store does not run anything as root itself. What needs it is the system's own
//! package manager, run through the system's password prompt: a package from the
//! system's repositories, a downloaded package file (see `package`), a build from
//! the AUR.
//!
//! The rest of the module is what an install is made of: the folders it uses
//! ([`Dirs`]), menu entries, starting programs, Flatpak, AppImages without FUSE, and
//! removing what was installed.

use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::http::Http;
use crumpet_fetch::model::Asset;
use std::path::{Path, PathBuf};

pub mod amazon;
pub(crate) mod appimage;
pub mod aur;
pub mod brew;
mod browser;
mod bundle;
mod carried;
mod click;
pub mod epic;
pub mod finish;
mod flatpak;
mod flatpak_size;
pub mod fonts;
mod game_folder;
pub mod gog;
pub mod itch;
pub mod journal;
mod launch;
pub mod launcher;
mod menu;
pub mod msi;
pub mod package;
pub mod providers;
mod remove;
pub mod scoop;
mod signature;
pub mod sparkle;
pub mod stage;
mod start_menu;
mod steam_devices;
pub mod unpacked;

pub use appimage::*;
pub use browser::*;
// Where things go on this device belongs to finding too (a catalog asks it).
pub use crumpet_fetch::dirs::*;
// What a file will be done with is decided in finding (`plan`); carried out here.
pub use crumpet_fetch::plan::*;
pub use flatpak::*;
pub use flatpak_size::*;
pub use game_folder::game_folder;
pub use launch::*;
pub use menu::*;
pub use remove::*;
pub use start_menu::start_menu_entry;

/// Copy a file out of the person's downloads folder to where an install expects
/// its download, and give its SHA-256. Refused for a file anywhere else: such an
/// address must never be a way to reach other files on the device.
fn copy_downloaded(from: &Path, to: &Path, dirs: &Dirs) -> Result<String> {
    use sha2::{Digest, Sha256};
    use std::io::{Read, Write};
    let no = || Error::Unsupported("That file is not in your downloads folder any more.".to_string());
    let inside = dirs.downloads.canonicalize().map_err(|_| no())?;
    let from = from.canonicalize().map_err(|_| no())?;
    if !from.starts_with(&inside) || !from.is_file() {
        return Err(no());
    }
    if let Some(folder) = to.parent() {
        std::fs::create_dir_all(folder)?;
    }
    // Already where it is wanted (a torrent of one file): read, not copied onto itself.
    let same = to.canonicalize().is_ok_and(|to| to == from);
    let mut reader = std::fs::File::open(&from)?;
    let mut writer = if same { None } else { Some(std::fs::File::create(to)?) };
    let mut hash = Sha256::new();
    let mut buffer = vec![0u8; 1 << 16];
    loop {
        let read = reader.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hash.update(&buffer[..read]);
        if let Some(writer) = writer.as_mut() {
            writer.write_all(&buffer[..read])?;
        }
    }
    Ok(crumpet_fetch::http::hex(&hash.finalize()))
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Outcome {
    /// One sentence for the UI.
    pub message: String,
    pub file: Option<PathBuf>,
    /// The store placed the app itself (AppImage), so deleting `file` uninstalls it.
    pub store_managed: bool,
    /// The Flatpak app a downloaded bundle became (`org.example.App`): Flatpak keeps it
    /// from here on, and this is the name it is started and removed by.
    pub flatpak_app: Option<String>,
    /// The system package a package file became (`apt:google-chrome-stable`): its
    /// package manager keeps it from here on, and it is opened, updated and removed
    /// as that package.
    pub package: Option<String>,
    /// The software source that package set up for itself (`dl.google.com`).
    pub source: Option<String>,
}

/// Does this step fetch a file into the downloads folder? Package managers, Flatpak,
/// other stores and web apps do not: they have their own places, or none.
pub fn saves_a_file(action: &Action) -> bool {
    match action {
        // On Android an APK to install is a parcel in Crumpet Market's own folder (see
        // `parcel_folder`): there is no place to choose for it.
        Action::AndroidInstaller => !cfg!(target_os = "android"),
        Action::OpenFile | Action::PlaceAppImage | Action::Reveal | Action::WindowsApp | Action::RunSilently => true,
        _ => false,
    }
}

/// Run as root: the command after the text, then GRUB's menu written again where GRUB
/// is what starts the computer. The kernel the computer had stays the one GRUB starts
/// first (`GRUB_TOP_LEVEL`, GRUB 2.12's): a second kernel, linux-lts, sorted ahead of
/// it and became the default, the usual one moved into "Advanced options" (A04).
/// Where the person set `GRUB_TOP_LEVEL` themselves it is left alone. Fixed text.
/// [Written to GRUB 2.12's documentation; not yet run on the Lab's arch-desktop.]
const WITH_GRUB_MENU: &str = "before=$(ls /boot/vmlinuz-* 2>/dev/null | head -n 1); \"$@\" || exit $?; \
    if [ -f /boot/grub/grub.cfg ] && command -v grub-mkconfig >/dev/null; then \
    if [ -n \"$before\" ] && [ -f /etc/default/grub ] && ! grep -q '^GRUB_TOP_LEVEL=' /etc/default/grub; then \
    printf '\\n# Crumpet Market: the kernel this computer had stays the one it starts first.\\nGRUB_TOP_LEVEL=\"%s\"\\n' \"$before\" >> /etc/default/grub; fi; \
    grub-mkconfig -o /boot/grub/grub.cfg; fi"; // (not shown)

/// An install by apt that waits up to two minutes for another one to end: a new Ubuntu fetches
/// its updates by itself in its first minutes, and apt gives up at once where it may not wait.
fn waiting_its_turn(mut command: Vec<&str>) -> Vec<&str> {
    if command.starts_with(&["apt-get", "install"]) {
        command.splice(2..2, ["-o", "DPkg::Lock::Timeout=120"]); // (not shown)
    }
    command
}

/// The shell text that runs an install as root with what belongs to it, for one password:
/// `lists` before it (see `os::fresh_lists_first`), and after Flatpak its source of apps,
/// without which nothing can be installed with it. (Where adding that fails,
/// [`add_flathub`] is asked again, and says why.)
fn around_install(lists: Option<&str>, flathub: bool) -> Option<String> {
    let after = match flathub {
        true => format!("\"$@\" || exit $?; flatpak remote-add --if-not-exists flathub {FLATHUB_REPO} || true"), // (not shown)
        false => "exec \"$@\"".to_string(),
    };
    // (Whatever the person keeps to themselves by their own umask: what is made here is for
    // everyone. Flatpak could not be read by the one who had it installed.)
    (lists.is_some() || flathub).then(|| format!("umask 022; {}{after}", lists.unwrap_or_default()))
    // (not shown)
}

/// Is this one of Arch's kernel packages (linux, linux-lts, linux-zen, CachyOS's)?
pub fn is_kernel_package(name: &str) -> bool {
    matches!(name, "linux" | "linux-lts" | "linux-zen" | "linux-hardened" | "linux-rt" | "linux-rt-lts") // (not shown)
        || (name.starts_with("linux-cachyos") && !name.ends_with("-headers") && !name.contains("nvidia") && !name.contains("zfs"))
}

/// Can this step finish with nobody there? Putting an AppImage in place, Flatpak, a
/// web app, and a command that needs no password can. An installer that opens, a
/// terminal, another store and anything run as administrator need the person. So does an
/// Android app on Linux: its engine closes the app, if it is open, to put a newer one in.
pub fn unattended(plan: &InstallPlan) -> bool {
    match plan.action {
        Action::PlaceAppImage
        | Action::PlaceArchive
        | Action::PlaceFont
        | Action::UpdateMacApp
        | Action::Flatpak
        | Action::FlatpakBundle
        | Action::Click
        | Action::WebApp
        | Action::RunSilently => true,
        Action::RunCommand => {
            // (Homebrew and Scoop are set up first where they are missing, as after a move to
            // another computer: Homebrew asks for the password then.)
            plan.command.as_deref().is_some_and(|command| match command.split_whitespace().next() {
                Some("sudo") => false,
                Some("brew") => brew::is_set_up(),   // (not shown)
                Some("scoop") => scoop::is_set_up(), // (not shown)
                _ => true,
            })
        }
        _ => false,
    }
}

/// Can the update of `here` finish with nobody there? As [`unattended`]; and an archive in
/// which nothing was found to start went to the person's downloads, and another would only
/// be put beside it.
pub fn unattended_update(plan: &InstallPlan, here: &crumpet_fetch::library::InstalledApp) -> bool {
    unattended(plan) && (plan.action != Action::PlaceArchive || here.store_managed)
}

/// The plan for a file the store would not install here: fetch it, check it, and show
/// where it was put. Nothing is run.
pub fn save_only() -> InstallPlan {
    InstallPlan {
        action: Action::Reveal,
        verb: "Download".to_string(),
        steps: vec!["Download the file".to_string(), "Show it in your downloads folder".to_string()],
        command: None,
    }
}

/// Carry out `plan` for `asset`. `open` is how files are handed to the system
/// ([`open_with_system`] in the app; a recorder in tests).
pub fn execute(
    plan: &InstallPlan,
    asset: &Asset,
    http: &dyn Http,
    dirs: &Dirs,
    open: &dyn Fn(&Path) -> Result<()>,
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<Outcome> {
    execute_accepting(plan, asset, http, dirs, open, &[], progress)
}

/// The same, where the person accepted these licence agreements (their keys, see
/// `agreements`): an install that would accept another for them stops instead. What a
/// downloaded Flatpak file may take the place of is said here too ([`holds`],
/// [`may_replace`]): with neither, one never does.
pub fn execute_accepting(
    plan: &InstallPlan,
    asset: &Asset,
    http: &dyn Http,
    dirs: &Dirs,
    open: &dyn Fn(&Path) -> Result<()>,
    accepted: &[String],
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<Outcome> {
    execute_on(&crate::os::RealHost, plan, asset, http, dirs, open, accepted, progress)
}

/// Which app a web address stands for in the person's library: a game in Xbox Cloud
/// Gaming, else the site itself, whichever of its pages the app opens on.
fn site_id(url: &str) -> String {
    if let Some(game) = crumpet_fetch::source::xcloud::game_at(url) {
        return game.to_string();
    }
    let host = url.trim_start_matches("https://").split('/').next().unwrap_or_default();
    format!("web:{host}") // (not shown)
}

/// [`execute_accepting`] on the computer `host` is: a package file's install asks
/// it what the file is and runs its package manager through it (see `package`).
/// A client gives the one it uses for system updates, which on a TV asks for the
/// password on screen; a demonstration or a test gives a made-up one.
#[allow(clippy::too_many_arguments)]
pub fn execute_on(
    host: &dyn crate::os::Host,
    plan: &InstallPlan,
    asset: &Asset,
    http: &dyn Http,
    dirs: &Dirs,
    open: &dyn Fn(&Path) -> Result<()>,
    accepted: &[String],
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<Outcome> {
    execute_for(None, host, plan, asset, http, dirs, open, accepted, progress)
}

/// Look at the file that came before anything is done with it: who signed a Windows
/// program, and which trackers are in an Android app. Kept for the app's page (see
/// `crumpet_fetch::looked`). `checked` is that it is the very file its source says.
///
/// The one thing that stops an install here is a Windows program that was changed after
/// its maker signed it, unless its source's own checksum says it should be so.
fn look_at(
    app: Option<ForApp>,
    plan: &InstallPlan,
    asset: &Asset,
    dirs: &Dirs,
    file: &Path,
    sha256: &str,
    checked: bool,
) -> Result<()> {
    use crumpet_fetch::looked::{keep, Looked};
    let opened = matches!(plan.action, Action::OpenFile | Action::RunSilently | Action::Reveal);
    let signature = if opened { signature::of(file) } else { None };
    let android = file.extension().is_some_and(|kind| kind.eq_ignore_ascii_case("apk"));
    let trackers = if android { crumpet_fetch::trackers::in_file(file) } else { None };
    let refused = signature::refused(signature.as_ref(), checked);
    if let Some(app) = app.filter(|_| signature.is_none() && trackers.is_none()) {
        crumpet_fetch::looked::forget(&dirs.cache, app.id);
    } else if let Some(app) = app {
        let looked = Looked {
            file: asset.name.clone(),
            url: asset.url.clone(),
            sha256: sha256.to_string(),
            size: file.metadata().map_or(0, |file| file.len()),
            date: crumpet_fetch::model::date_from_unix(crumpet_fetch::library::now_unix() as i64),
            signature,
            trackers,
        };
        keep(&dirs.cache, app.id, &looked);
    }
    match refused {
        Some(why) => Err(Error::Unsupported(why.to_string())),
        None => Ok(()),
    }
}

/// Which app an install is for.
#[derive(Debug, Clone, Copy)]
pub struct ForApp<'a> {
    pub id: &'a str,
    /// The library's entry for it, where it is installed already.
    pub here: Option<&'a crumpet_fetch::library::InstalledApp>,
}

/// [`execute_on`] for the app `app`. A Windows program is set up in the folder that is
/// that app's (see `winrun::folder_for_app`), so that a newer version finds the Windows
/// the older one had, with everything in it. Without it a Windows program goes by its
/// address, and a newer version may start in an empty Windows, the old one left on disk.
#[allow(clippy::too_many_arguments)]
pub fn execute_for(
    app: Option<ForApp>,
    host: &dyn crate::os::Host,
    plan: &InstallPlan,
    asset: &Asset,
    http: &dyn Http,
    dirs: &Dirs,
    open: &dyn Fn(&Path) -> Result<()>,
    accepted: &[String],
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<Outcome> {
    journal::note(format!("Installing {} ({:?})", asset.name, plan.action)); // (not shown)
    let done = execute_step(app, host, plan, asset, http, dirs, open, accepted, progress);
    match &done {
        Ok(outcome) => journal::note(format!("Done: {}", outcome.message)), // (not shown)
        Err(e) => journal::note(format!("Failed: {e}")),                    // (not shown)
    }
    done
}

#[allow(clippy::too_many_arguments)]
fn execute_step(
    app: Option<ForApp>,
    host: &dyn crate::os::Host,
    plan: &InstallPlan,
    asset: &Asset,
    http: &dyn Http,
    dirs: &Dirs,
    open: &dyn Fn(&Path) -> Result<()>,
    accepted: &[String],
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<Outcome> {
    if plan.action == Action::ShowCommand {
        let command = plan.command.clone().unwrap_or_default();
        return Ok(Outcome {
            message: format!("Run in a terminal: {command}"),
            file: None,
            store_managed: false,
            flatpak_app: None,
            package: None,
            source: None,
        });
    }
    if plan.action == Action::RunCommand {
        // The command is one this store built from a checked name: words, no quoting.
        let command = plan.command.clone().unwrap_or_default();
        // (Scoop and Homebrew are set up where they are not there yet, and asked again
        // about a program they have: more than one command.)
        // (A made-up computer has neither, and is asked as it is for the rest.)
        let words: Vec<&str> = command.split_whitespace().collect();
        let own = match words[..] {
            ["scoop" | "brew", "install", _] if !host.is_this_computer() => {
                let ended = host.stream(words[0], &words[1..], &mut |line| journal::note_said(words[0], line));
                Some(ended.and_then(|code| match code {
                    0 => Ok(()),
                    code => Err(crate::said::not_installed(words[0], &code.to_string())),
                }))
            }
            ["scoop", "install", key] => Some(scoop::install(http, dirs, key, progress)), // (not shown)
            ["brew", "install", name] => Some(brew::install(http, dirs, name, progress)), // (not shown)
            _ => None,
        };
        if let Some(done) = own {
            done?;
            return Ok(Outcome { message: "Installed.".to_string(), ..Outcome::default() });
        }
        let mut words = command.split_whitespace();
        let (program, rest): (PathBuf, Vec<&str>) = match words.next() {
            // "sudo" stands for "as administrator": the desktop's own prompt does that here.
            Some("sudo") => (dirs.elevate.clone(), words.collect()),
            Some(program) => (PathBuf::from(program), words.collect()),
            None => return Err(Error::Unsupported("There is nothing to run.".to_string())),
        };
        let what = rest.first().copied().unwrap_or("it");
        // On Arch, one package brought in while the rest wait is how a system is
        // broken (see `os::lists_ahead`): the system is updated first.
        // (Asked where the password prompt is the system's own: a stand-in for it
        // is a test's, which has no Arch to ask.)
        let real = program.file_name().is_some_and(|name| name == "pkexec");
        if real && what == "pacman" && rest.get(1) == Some(&"-S") && crate::os::lists_ahead(&crate::os::RealHost) {
            return Err(crate::said::update_first());
        }
        // A graphics driver it needs is named, not left to pacman's first pick.
        let chosen = match (real, what, rest.get(1), rest.last()) {
            (true, "pacman", Some(&"-S"), Some(package)) => providers::gpu_providers(&crate::os::RealHost, package),
            _ => Vec::new(),
        };
        if !chosen.is_empty() {
            let said = format!("Graphics drivers chosen for this device: {}", chosen.join(" ")); // (not shown)
            journal::note(said);
        }
        let rest: Vec<&str> = rest.into_iter().chain(chosen.iter().map(String::as_str)).collect();
        let rest = if real { waiting_its_turn(rest) } else { rest };
        // A kernel (the second one Crumpet Market offers to keep) is put in GRUB's menu
        // with the same password: installed alone it was not there to choose (A23).
        // Limine's hook and kernel-install add their own entries. [Not yet run on a
        // real GRUB.]
        let kernel = rest.first() == Some(&"pacman")
            && rest.get(1) == Some(&"-S")
            && rest.last().is_some_and(|name| is_kernel_package(name));
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let around = match kernel && command.starts_with("sudo ") {
            true => Some(WITH_GRUB_MENU.to_string()),
            false if real => {
                let lists = crate::os::fresh_lists_first(host, &rest, now);
                around_install(lists, asset.url == FLATHUB_REPO)
            }
            false => None,
        };
        let rest = match &around {
            Some(text) => [&["sh", "-c", text.as_str(), "sh"][..], &rest[..]].concat(),
            None => rest,
        };
        run_program(&program, &rest, if command.starts_with("sudo ") { what } else { "The installer" }, progress)?;
        return Ok(Outcome {
            message: "Installed.".to_string(),
            file: None,
            store_managed: false,
            flatpak_app: None,
            package: None,
            source: None,
        });
    }
    if matches!(plan.action, Action::UpdateMacApp | Action::UpgradeMacApp) {
        let id = app.and_then(|app| crumpet_fetch::model::AppId::parse(app.id));
        let id = id.filter(|id| id.source == crumpet_fetch::model::SourceKind::Sparkle);
        let id = id.ok_or_else(|| Error::Unsupported("It was not said which app to update.".to_string()))?; // (not shown)
                                                                                                            // (A made-up Mac's apps are not looked for among this one's.)
        if !host.is_this_computer() {
            return Err(sparkle::only_on_a_mac());
        }
        let asked = sparkle::Asked { url: &asset.url, knowing: plan.action == Action::UpgradeMacApp };
        let message = match sparkle::update(http, dirs, &id.key, &asked, progress)? {
            true => "Signature verified. Updated.",
            false => crumpet_fetch::catalog::NEWEST_HERE,
        };
        return Ok(Outcome { message: message.to_string(), ..Outcome::default() });
    }
    if plan.action == Action::PlaceFont {
        let folder = fonts::install(http, dirs, &asset.url, progress)?;
        return Ok(Outcome {
            message: "Checksum verified. Installed. Apps you open from now on can use it.".to_string(),
            file: Some(folder),
            store_managed: true,
            ..Outcome::default()
        });
    }
    if plan.action == Action::BuildFromAur {
        let name = asset.name.split_whitespace().next().unwrap_or(&asset.name);
        return aur::carry_out(&crate::os::RealHost, http, dirs, name, &[], progress);
    }
    // A GOG game's installer for another system, only saved: fetched the same way.
    if plan.action == Action::Reveal && gog::parts_of(&asset.url).is_some() {
        return gog::carry_out(http, dirs, asset, open, accepted, true, progress);
    }
    if plan.action == Action::GogGame {
        return gog::carry_out(http, dirs, asset, open, accepted, false, progress);
    }
    if plan.action == Action::EpicGame {
        return epic::carry_out(http, dirs, asset, progress);
    }
    // (It takes the game's folder and the add-ons it needs, which no asset says.)
    if plan.action == Action::AddOn {
        return Err(Error::Unsupported("An add-on is installed from its page, into the game it is for.".to_string()));
    }
    if plan.action == Action::Extension {
        return Err(Error::Unsupported("An add-on is installed from its page, into the app it is for.".to_string()));
    }
    if plan.action == Action::ServerApp {
        // Asks more of the person than a file does (folders, an account): see `servers`.
        return Err(Error::Unsupported("This app is set up from its own page.".to_string()));
    }
    if plan.action == Action::OpenLauncher {
        return launcher::carry_out(dirs, asset);
    }

    if plan.action == Action::ItchGame {
        return itch::carry_out(app, http, dirs, asset, open, accepted, progress);
    }

    if plan.action == Action::Torrent {
        // Only ever a magnet link this store wrote out itself (see `torrent`).
        if crumpet_fetch::torrent::from_magnet(&asset.url).is_none() {
            return Err(Error::Unsupported("That is not a torrent's link.".to_string()));
        }
        open(Path::new(&asset.url)).map_err(|e| {
            // (What the system said of it is for the log, in its own words.)
            journal::note(format!("No torrent app took the link: {e}")); // (not shown)
            crate::said::needs(
                "This needs a torrent app.",
                "No torrent app on this device took the link.",
                crumpet_fetch::told::Helper::TorrentApp,
            )
        })?;
        return Ok(Outcome {
            message: "Your torrent client is taking it from here.".to_string(),
            file: None,
            store_managed: false,
            flatpak_app: None,
            package: None,
            source: None,
        });
    }

    let play_package = asset.url.rsplit_once("details?id=").map(|(_, package)| package).unwrap_or_default();
    if plan.action == Action::SetUpGooglePlay {
        // (Before the setup, which would be for nothing.)
        crate::teacake::not_from_elsewhere(dirs, app, play_package)?;
        // (Said yes to by the client's question: see `teacake::before_google_play`.)
        if !accepted.contains(&crumpet_fetch::teacake::googles_terms().key) {
            return Err(crumpet_fetch::told::Told::new("Google Play has to be set up first.")
                .detail("Crumpet Market shows what that means, and sets it up once you agree.")
                .into());
        }
        let start_over = accepted.iter().any(|key| key == crumpet_fetch::teacake::STARTS_OVER);
        if crate::teacake::set_up(http, dirs, crate::teacake::With::GooglePlay { start_over }, progress)? {
            return Err(crumpet_fetch::told::Told::new("Restart this computer, then install {name}.")
                .plain("Restart this computer, then install this app.")
                .detail("Google Play is set up. It starts working after a restart.")
                .action(crumpet_fetch::told::Action::Restart)
                .into());
        }
    }

    if matches!(plan.action, Action::GooglePlay | Action::SetUpGooglePlay) {
        let started_by = crate::teacake::get_from_play(dirs, app, play_package, progress)?;
        let message = match started_by {
            Some(_) => "Installed from Google Play.",
            None => "Google Play is taking it from here. Once it is installed there, it is in your Library.",
        };
        return Ok(Outcome {
            message: message.to_string(),
            store_managed: started_by.is_some(),
            file: started_by,
            flatpak_app: None,
            package: None,
            source: None,
        });
    }

    if plan.action == Action::OpenStore {
        if !store_link_ok(&asset.url) {
            return Err(Error::Unsupported(format!("Refusing to open \"{}\": not a store link", asset.url)));
        }
        let page = crumpet_fetch::source::live::buying_page(&asset.url);
        let opened = open(Path::new(page.unwrap_or(&asset.url)));
        if asset.url.starts_with(crumpet_fetch::source::huggingface::POCKETPAL) {
            opened.map_err(|e| {
                journal::note(format!("PocketPal AI did not open: {e}")); // (not shown)
                crate::said::no_pocketpal()
            })?;
        } else {
            opened?;
        }
        let store = if asset.url.starts_with("steam://") {
            "Steam"
        } else if asset.url.starts_with("macappstore://") {
            "The App Store"
        } else if asset.url.starts_with("ms-windows-store://") {
            "The Microsoft Store"
        } else if asset.url.starts_with("https://play.google.com/") {
            "Google Play"
        } else if asset.url.starts_with(crumpet_fetch::source::huggingface::POCKETPAL) {
            "PocketPal AI"
        } else {
            "Your browser"
        };
        // Only its page there, to buy it or look at it: nothing is being installed.
        let message = match asset.url.starts_with("steam://store/") {
            true => "Its page is open in Steam.".to_string(),
            false if page.is_some() => {
                format!("{}'s page is open. Once you have bought it, come back and install it from here.", asset.name)
            }
            false => format!("{store} is taking it from here. Come back when it has finished."),
        };
        return Ok(Outcome {
            message,
            file: None,
            store_managed: false,
            flatpak_app: None,
            package: None,
            source: None,
        });
    }

    if plan.action == Action::Flatpak {
        let id = asset.name.as_str();
        // A store the person added, by the name Flatpak has for it.
        if let Some((remote, what)) = crumpet_fetch::source::flatpaks::asset_from(asset) {
            flatpak::install_from_store(dirs, remote, what, progress)?;
            let store = crumpet_fetch::source::flatpaks::title(&dirs.flatpak_roots, remote);
            return Ok(Outcome {
                message: format!("Installed from {store}. It is in your app menu."),
                file: None,
                store_managed: false,
                flatpak_app: None,
                package: None,
                source: None,
            });
        }
        // Fedora's own remote, where it has the app and Flathub is off; else Flathub.
        let remote = match asset.url.starts_with(crumpet_fetch::source::flathub::FEDORA_REMOTE) {
            true => "fedora",
            false => "flathub",
        };
        let from = place_for(dirs, remote)?;
        // (Not with an update, which nobody may be there for.)
        if id == steam_devices::STEAM && !crumpet_fetch::source::flathub::is_installed(&dirs.flatpak_roots, id) {
            steam_devices::put_in(host, progress);
            if !progress(0, None) {
                return Err(Error::Cancelled);
            }
        }
        let install = |place: &[&str], what: &str, progress: &mut dyn FnMut(u64, Option<u64>) -> bool| {
            let mut args = vec!["install"];
            // (Never from a source of the person's that only has the name.)
            args.extend_from_slice(if from == Place::System { &["--system"] } else { place });
            // Not "--noninteractive": that also silences how far it has got. Nothing
            // is asked all the same: every question is answered with yes.
            args.extend_from_slice(&["--assumeyes", "--or-update", remote, what]);
            run_flatpak(dirs, &args, progress)
        };
        let mut done = install(&[], id, progress);
        // An add-on Flathub has in several versions: Flatpak asks which, and with
        // nobody to answer, gives up. The one its app takes is asked for by its full
        // name. [The first one tried for real, in six versions, failed without this.]
        let mut what = id.to_string();
        let asked_which = "No ref chosen"; // (not shown)
                                           // (What the tool said is under the line the person is told: `said::not_installed`.)
        let tool_said = |done: &Result<()>, what: &str| done.as_ref().is_err_and(|e| e.told("").detail.contains(what));
        if tool_said(&done, asked_which) {
            if let Some(version) = flatpak::add_on_to_install(dirs, id) {
                journal::note(format!("Flathub has several versions of it. Installing {version}.")); // (not shown)
                what = version;
                done = install(&[], &what, progress);
            }
        }
        let twice = "multiple installations"; // (not shown)
        match done {
            // Flathub is set up twice on this device, for everyone and for this person
            // alone (installing a Flatpak file for one person adds the second), and
            // Flatpak will not choose between them unasked. For this person, then:
            // that never needs a password. Only where theirs is seen to be the real
            // one; otherwise the system's.
            done if tool_said(&done, twice) => {
                let place = if from == Place::AnyOrOwn { "--user" } else { "--system" }; // (not shown)
                install(&[place], &what, progress)?
            }
            done => done?,
        }
        // An add-on is not an app with an entry in the menu: its app uses it.
        let roots = &dirs.flatpak_roots;
        let add_on = crumpet_fetch::source::flathub::is_installed(roots, id)
            && !crumpet_fetch::source::flathub::can_be_started(roots, id);
        return Ok(Outcome {
            message: match add_on {
                true => "Installed from Flathub. The app it adds to will find it the next time it starts.",
                false => "Installed from Flathub. It is in your app menu.",
            }
            .to_string(),
            file: None,
            store_managed: false,
            flatpak_app: None,
            package: None,
            source: None,
        });
    }
    // On a computer or phone a web app is a shortcut to the site in the usual browser.
    if plan.action == Action::WebApp && !asset.info.as_ref().is_some_and(|info| info.tv) {
        let entry = write_web_shortcut(dirs, &site_id(&asset.url), &asset.name, &asset.url)?;
        let how = match web_opener(dirs) {
            Some(browser) if browser.browser.own_window() => "It opens in a window of its own.",
            _ => "It opens in your browser.",
        };
        return Ok(Outcome {
            message: format!("{} is among your apps. {how}", asset.name),
            file: Some(entry),
            store_managed: false,
            flatpak_app: None,
            package: None,
            source: None,
        });
    }
    if plan.action == Action::WebApp {
        // The store installs Crumpet Browser itself before it gets here; this is for a caller
        // that did not.
        let browser = find_tv_browser(dirs).ok_or_else(|| {
            crate::said::needs(
                "Web apps on a TV need Crumpet Browser.",
                "Web apps open in Crumpet Browser, a browser for TVs, which isn't on this device.",
                crumpet_fetch::told::Helper::Browser,
            )
        })?;
        let entry = menu::tv_web_entry(dirs, &site_id(&asset.url), &asset.name, &asset.url, &browser)?;
        return Ok(Outcome {
            message: format!("{} is in this TV's app list. It opens in Crumpet Browser.", asset.name),
            file: Some(entry),
            store_managed: false,
            flatpak_app: None,
            package: None,
            source: None,
        });
    }

    // The app that runs AI models has to be here first: where it keeps them is known then.
    let jan = match plan.action == Action::AiModel {
        true => Some(crate::ai_models::Jan::here(dirs).ok_or_else(crate::said::no_jan)?),
        false => None,
    };
    // Nor is a model fetched that nobody gives a checksum for, or that is there already.
    if let Some(jan) = &jan {
        if checkable_digest(asset).is_none() {
            return Err(Error::Unsupported(
                "There is no checksum for this model, so it was not installed.".to_string(),
            ));
        }
        crate::ai_models::can_be_kept(asset)?;
        if let Some(theirs) = crate::ai_models::already_theirs(jan, asset) {
            return Ok(Outcome {
                message: "Jan has this model already. Open it there.".to_string(),
                file: Some(theirs),
                store_managed: false,
                flatpak_app: None,
                package: None,
                source: None,
            });
        }
    }

    // Teacake checks that a file is signed, not who by: only the checksum its source gives
    // says that this is the file it should be.
    if plan.action == Action::AndroidApp && checkable_digest(asset).is_none() {
        return Err(Error::Unsupported("There is no checksum for this app, so it was not installed.".to_string()));
    }

    // The phone's service takes any package it is given: what OpenStore says of the file
    // is the only check there is, and one it says nothing of is not installed.
    if plan.action == Action::Click && checkable_sha512(asset).is_none() {
        return Err(Error::Unsupported(
            "OpenStore gives no checksum for this app, so it was not installed.".to_string(),
        ));
    }

    let folder = parcel_folder(plan, dirs);
    #[cfg(unix)]
    if plan.action == Action::SystemPackage {
        use std::os::unix::fs::PermissionsExt;
        std::fs::create_dir_all(&folder)?;
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o700))?;
    }
    // Fetched under a name of its own, and given its real one only once it has been
    // checked: a file in the downloads folder is never one that failed its check,
    // and never takes the place of one the person already has there.
    let staged = staged_for(&folder, asset);
    // A package kept a moment ago for the person's answer (see `keep_package`): used,
    // not fetched again. Its checksum is checked as a fetched one is.
    let reused = matches!(plan.action, Action::SystemPackage | Action::FlatpakBundle)
        && take_kept_package(&folder, asset, &staged);
    if !reused {
        journal::note(format!("Fetching {}", asset.url)); // (not shown)
    }
    let actual = match asset.url.strip_prefix(crumpet_fetch::torrent::DOWNLOADED) {
        _ if reused => sha256_of(&staged)?,
        // A file a torrent brought, already on this device: copied from where it
        // lies, which must be the person's downloads folder and nowhere else.
        Some(lying) => copy_downloaded(Path::new(lying), &staged, dirs)?,
        // Paused (or stopped by the network), what has come is kept beside it, and
        // the next install of the same file carries on from there.
        None => match crumpet_fetch::source::live::Bought::read(&asset.url) {
            // Bought at a store the person added: it says where the file is, for a
            // short while, to whoever shows that they bought it. (That address is a key
            // of sorts, and is not written to the log.)
            Some(bought) => {
                let address = crumpet_fetch_accounts::store_account::file_address(http, &bought)?;
                crumpet_fetch::http::download_signed(http, &address, &staged, progress)?
            }
            // The same with itch.io, for the account that signed in.
            None => match crumpet_fetch::account::ItchDownload::read(&asset.url) {
                Some(file) => {
                    crumpet_fetch::http::download_signed(http, &itch::address_of(http, &file)?, &staged, progress)?
                }
                None => http.download_resuming(&asset.url, &staged, progress)?,
            },
        },
    };
    let size = std::fs::metadata(&staged).map(|file| file.len()).unwrap_or(0);
    journal::note(format!("Fetched {size} bytes, SHA-256 {actual}")); // (not shown)
    let expected = checkable_digest(asset);
    match expected {
        Some(expected) => journal::note(format!("The source says SHA-256 {expected}")), // (not shown)
        None => journal::note("The source gives no checksum that can be checked"),      // (not shown)
    }
    if let Some(expected) = expected {
        if !expected.eq_ignore_ascii_case(&actual) {
            let _ = std::fs::remove_file(&staged);
            return Err(Error::DigestMismatch { expected: expected.to_string(), actual });
        }
    }
    if let Some(expected) = checkable_sha512(asset) {
        let actual = sha512_of(&staged)?;
        if !expected.eq_ignore_ascii_case(&actual) {
            let _ = std::fs::remove_file(&staged);
            return Err(Error::DigestMismatch { expected: expected.to_string(), actual });
        }
    }
    let dest = match plan.action {
        // (Found again by its name.)
        Action::NewSystem => folder.join(safe_file_name(&asset.name)),
        _ => free_name(&folder, &safe_file_name(&asset.name)),
    };
    // Teacake may have a long way to go before it takes the file (see `sweep_parcels`).
    let _turn = (plan.action == Action::AndroidApp).then(|| crumpet_fetch::turn::Turn::wait(&dest));
    let moved = match plan.action {
        Action::NewSystem => crate::new_system::keep(&dirs.cache, &staged, &dest),
        _ => std::fs::rename(&staged, &dest),
    };
    if let Err(e) = moved {
        let _ = std::fs::remove_file(&staged);
        return Err(e.into());
    }
    journal::note(format!("to {}", dest.display())); // (not shown)
                                                     // Only claim what was done: a digest in a format we cannot check is not a check.
    let verified = if expected.is_some() || checkable_sha512(asset).is_some() { "Checksum verified. " } else { "" };

    if let Err(e) = look_at(app, plan, asset, dirs, &dest, &actual, !verified.is_empty()) {
        let _ = std::fs::remove_file(&dest);
        return Err(e);
    }

    match plan.action {
        Action::PlaceAppImage => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&dest, std::fs::Permissions::from_mode(0o755))?;
            }
            put_appimage(app, dirs, &dest, &safe_file_name(&asset.name), verified)
        }
        Action::PlaceArchive => {
            let known_as = app.map(|app| app.id).unwrap_or(&asset.url);
            let here = app.and_then(|app| app.here);
            let folder = unpacked::folder_for_app(dirs, known_as, here);
            // What the program may be called: as its project is, or as the archive.
            let project = known_as.rsplit(['/', ':']).next().unwrap_or_default();
            let done = unpacked::install(dirs, &dest, &folder, &[project, &asset.name], progress);
            match done {
                Ok(unpacked::Unpacked::Ready(run)) => {
                    let _ = std::fs::remove_file(&dest);
                    crumpet_fetch::library::on_disk(&run);
                    Ok(Outcome {
                        message: format!("{verified}Installed to {}", folder.display()),
                        file: Some(run),
                        store_managed: true,
                        flatpak_app: None,
                        package: None,
                        source: None,
                    })
                }
                Ok(unpacked::Unpacked::AppImage(file)) => {
                    let _ = std::fs::remove_file(&dest);
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::PermissionsExt;
                        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755))?;
                    }
                    // Its name has no version in it that could be told: the archive's has.
                    let name = safe_file_name(&asset.name);
                    let stem = unpacked::without_ending(&name);
                    let placed = put_appimage(app, dirs, &file, &format!("{stem}.AppImage"), verified);
                    unpacked::clear_work(&folder);
                    placed
                }
                // Nothing in it to start. One that is installed stays as it is; for the
                // rest, what was fetched is the person's to look at.
                Ok(unpacked::Unpacked::NoProgram) if here.is_some_and(|here| here.store_managed) => {
                    let _ = std::fs::remove_file(&dest);
                    Err(Error::Unsupported(
                        "The new version has no program in it that Crumpet Market can start. The one you have was left as it is."
                            .to_string(),
                    ))
                }
                Ok(unpacked::Unpacked::NoProgram) => {
                    std::fs::create_dir_all(&dirs.downloads)?;
                    let kept = free_name(&dirs.downloads, &safe_file_name(&asset.name));
                    if std::fs::rename(&dest, &kept).is_err() {
                        let copied = std::fs::copy(&dest, &kept);
                        let _ = std::fs::remove_file(&dest);
                        copied?;
                    }
                    let _ = open(&dirs.downloads);
                    Ok(Outcome {
                        message: format!(
                            "{verified}There is no program in it that Crumpet Market can start. Saved to {}",
                            kept.display()
                        ),
                        file: Some(kept),
                        store_managed: false,
                        flatpak_app: None,
                        package: None,
                        source: None,
                    })
                }
                Err(e) => {
                    let _ = std::fs::remove_file(&dest);
                    Err(e)
                }
            }
        }
        Action::SystemPackage => {
            let tool =
                PackageTool::of(plan).ok_or_else(|| Error::Unsupported("There is nothing to run.".to_string()))?;
            let source = asset.adds_source.as_deref();
            let done = package::carry_out_checked(host, tool, &dest, &actual, source, &asset.url, progress);
            // The package manager has its own copy now, or will not take it: either
            // way the file has done its work. Unless the person is to be asked about
            // the source it sets up: then it is kept for their answer, and not
            // downloaded a second time (see `kept_package`).
            let asking = matches!(&done, Err(Error::Told(told)) if matches!(told.action, crumpet_fetch::told::Action::AllowSource(_)));
            match asking {
                true => keep_package(&folder, asset, &dest),
                false => drop(std::fs::remove_file(&dest)),
            }
            let done = done?;
            journal::note(format!("{} is installed, version {}", done.id, done.version)); // (not shown)
            Ok(Outcome {
                message: match done.after_restart {
                    true => format!("{verified}Restart the computer to finish installing it."),
                    false => format!("{verified}Installed."),
                },
                file: None,
                store_managed: false,
                flatpak_app: None,
                package: Some(done.id.to_string()),
                source: done.source,
            })
        }
        Action::OpenFile => {
            // The download succeeded either way; a missing handler is not a failure.
            let message = match open(&dest) {
                Ok(()) => format!("{verified}Opened {} with your system installer", dest.display()),
                Err(_) => format!("{verified}Saved to {}. Open it to finish installing.", dest.display()),
            };
            Ok(Outcome {
                message,
                file: Some(dest),
                store_managed: false,
                flatpak_app: None,
                package: None,
                source: None,
            })
        }
        Action::RunSilently => {
            // Started, not waited for: it starts the new copy itself once it is done,
            // and this one leaves first. ("/S" is NSIS's word for asking nothing.)
            // [The installer was run this way over a running copy on Windows Server 2025:
            // it put the other version in place and started it. Not yet from here.]
            std::process::Command::new(&dest).arg("/S").stdin(std::process::Stdio::null()).spawn()?;
            Ok(Outcome {
                message: format!("{verified}Updating Crumpet Market…"),
                file: Some(dest),
                store_managed: false,
                flatpak_app: None,
                package: None,
                source: None,
            })
        }
        Action::Reveal => {
            // Failing to open a file manager is not a failed download.
            let _ = open(&dirs.downloads);
            Ok(Outcome {
                message: format!("{verified}Saved to {}", dest.display()),
                file: Some(dest),
                store_managed: false,
                flatpak_app: None,
                package: None,
                source: None,
            })
        }
        // On Android, opening an APK installs it through Android's own installer, which
        // asks the person first; this returns once it is installed (see the app's
        // `android::install_apk`). Elsewhere (a preview of a phone on a computer) there
        // is no installer to hand it to.
        Action::AndroidInstaller if cfg!(target_os = "android") => {
            let installed = open(&dest);
            // The parcel has done its work (or will not): Android keeps its own copy.
            let _ = std::fs::remove_file(&dest);
            installed?;
            Ok(Outcome {
                message: format!("{verified}Installed."),
                file: None,
                store_managed: false,
                flatpak_app: None,
                package: None,
                source: None,
            })
        }
        Action::AndroidInstaller => Err(Error::Unsupported(format!(
            "{verified}Saved to {}. Only Android itself can install it.",
            dest.display()
        ))),
        Action::FlatpakBundle => {
            let done = install_bundle(dirs, &dest, accepted, progress);
            // Whether or not it went through, the bundle has done its work. Unless the
            // person is to be asked about an app it would take the place of: then it is
            // kept for their answer, as a package is.
            let asking = matches!(&done, Err(Error::Told(told)) if matches!(told.action, crumpet_fetch::told::Action::AllowReplacing { .. }));
            match asking {
                true => keep_package(&folder, asset, &dest),
                false => drop(std::fs::remove_file(&dest)),
            }
            let flatpak_app = Some(done?);
            Ok(Outcome {
                message: format!("{verified}Installed with Flatpak. It is in your app menu."),
                file: None,
                store_managed: false,
                flatpak_app,
                package: None,
                source: None,
            })
        }
        Action::Click => {
            // Nobody is asked anything: the phone's service installs for whoever asks.
            // [Run on Ubuntu Touch 24.04, 2026-12-22.]
            let done = click::install(&dest, progress);
            let _ = std::fs::remove_file(&dest);
            done?;
            Ok(Outcome {
                message: format!("{verified}Installed. It is among your apps."),
                file: None,
                store_managed: false,
                flatpak_app: None,
                package: None,
                source: None,
            })
        }
        Action::WindowsApp => {
            let folder = match app {
                Some(app) => crate::winrun::folder_for_app(dirs, app.id, app.here),
                None => crate::winrun::folder_for(dirs, &asset.url),
            };
            let launcher = crate::winrun::install_in(&folder, http, dirs, &asset.url, &dest, accepted, progress);
            // The installer has done its work, or could not: either way it is not kept.
            let _ = std::fs::remove_file(&dest);
            Ok(Outcome {
                message: format!("{verified}Set up to run through Proton."),
                file: Some(launcher?),
                store_managed: true,
                flatpak_app: None,
                package: None,
                source: None,
            })
        }
        Action::AndroidApp => {
            let started_by = crate::teacake::install(http, dirs, app, asset, &dest, progress);
            // The engine has its own copy, or will not take it.
            let _ = std::fs::remove_file(&dest);
            let _ = std::fs::remove_file(crumpet_fetch::turn::lock_of(&dest));
            Ok(Outcome {
                message: format!("{verified}Set up to run through Teacake."),
                file: Some(started_by?),
                store_managed: true,
                flatpak_app: None,
                package: None,
                source: None,
            })
        }
        Action::AiModel => {
            let jan = jan.as_ref().expect("looked for above"); // (not shown)
            let placed = crate::ai_models::put(jan, asset, &actual, &dest);
            let _ = std::fs::remove_file(&dest);
            Ok(Outcome {
                message: format!("{verified}It is in Jan now. If Jan is open, close it and open it again to see it."),
                file: Some(placed?),
                store_managed: true,
                flatpak_app: None,
                package: None,
                source: None,
            })
        }
        // Nothing of it is installed yet: see `new_system`.
        Action::NewSystem => Ok(Outcome {
            message: format!("{verified}Press Continue to choose where it goes."),
            file: None,
            store_managed: false,
            flatpak_app: None,
            package: None,
            source: None,
        }),
        Action::ShowCommand
        | Action::RunCommand
        | Action::PlaceFont
        | Action::UpdateMacApp
        | Action::UpgradeMacApp
        | Action::BuildFromAur
        | Action::WebApp
        | Action::Flatpak
        | Action::Torrent
        | Action::GogGame
        | Action::EpicGame
        | Action::ItchGame
        | Action::OpenLauncher
        | Action::AddOn
        | Action::Extension
        | Action::ServerApp
        | Action::GooglePlay
        | Action::SetUpGooglePlay
        | Action::OpenStore => unreachable!("handled above"), // (not shown)
    }
}

/// Put an AppImage, fetched and checked, where the person's programs are.
fn put_appimage(app: Option<ForApp>, dirs: &Dirs, from: &Path, name: &str, verified: &str) -> Result<Outcome> {
    std::fs::create_dir_all(&dirs.applications)?;
    let mine = app.and_then(|app| app.here).filter(|here| here.store_managed);
    let mine = mine.and_then(|here| here.path.as_deref()).map(Path::new);
    let target = appimage::place_of_program(&dirs.applications, name, mine);
    // (Between two disks a file cannot be renamed.)
    if std::fs::rename(from, &target).is_err() {
        let copied = appimage::copy_into_place(from, &target);
        let _ = std::fs::remove_file(from);
        copied?;
    }
    // There for good before anything is said to be installed.
    crumpet_fetch::library::on_disk(&target);
    Ok(Outcome {
        message: format!("{verified}Installed to {}", target.display()),
        file: Some(target),
        store_managed: true,
        flatpak_app: None,
        package: None,
        source: None,
    })
}

/// A `.torrent` file a source published with its SHA-256: fetched by Crumpet Market and
/// checked, before any torrent client is handed it. A client fetching it from the
/// address itself would take whatever is there. Gives the checked file, in Crumpet Market's
/// cache, and the magnet link it stands for (for a client that is given only links);
/// `None` where there is nothing to check (a magnet link, no checksum).
pub fn checked_torrent(http: &dyn Http, asset: &Asset, dirs: &Dirs) -> Result<Option<(PathBuf, String)>> {
    let Some(expected) = checkable_digest(asset) else { return Ok(None) };
    if !(asset.url.starts_with("https://") || asset.url.starts_with("http://")) {
        return Ok(None);
    }
    let folder = dirs.cache.join("torrents-checked"); // (not shown)
    std::fs::create_dir_all(&folder)?;
    let file = folder.join(safe_file_name(&asset.name));
    let actual = http.download(&asset.url, &file, &mut |_, _| true)?;
    if !expected.eq_ignore_ascii_case(&actual) {
        let _ = std::fs::remove_file(&file);
        return Err(Error::DigestMismatch { expected: expected.to_string(), actual });
    }
    let torrent = std::fs::read(&file).map_err(Error::from).and_then(|bytes| crumpet_fetch::torrent::from_file(&bytes));
    match torrent {
        Ok(torrent) => Ok(Some((file, torrent.magnet()))),
        Err(e) => {
            let _ = std::fs::remove_file(&file);
            Err(e)
        }
    }
}

/// Where a file is fetched to before it is checked: under a name of its own, the same
/// each time for the same address, so that a paused download is found again.
fn staged_for(folder: &Path, asset: &Asset) -> PathBuf {
    use sha2::{Digest, Sha256};
    let address = crumpet_fetch::http::hex(&Sha256::digest(asset.url.as_bytes()));
    folder.join(format!(".{}.{}.download", safe_file_name(&asset.name), &address[..12]))
}

/// Where the file for this install is fetched to. Most go to the downloads folder,
/// where the person finds them. Some are only parcels, kept in Crumpet Market's own folder and
/// thrown away afterwards: a Flatpak bundle (Flatpak copies the app out of it), a
/// package file for the system's package manager, an archive that is unpacked, an AI model
/// (moved to where the app that runs it keeps its own), and an APK about to be installed.
/// The downloads folder there is storage other apps may write to (on
/// Android 7 to 10, any app allowed at shared storage), and a file swapped between
/// its check and Android's installer would be installed in its place; nothing else
/// can write where Crumpet Market keeps its own. A package file is installed as
/// root, so its folder is one only the person can open.
fn parcel_folder(plan: &InstallPlan, dirs: &Dirs) -> PathBuf {
    match plan.action {
        Action::FlatpakBundle => dirs.cache.join("bundles"),
        Action::SystemPackage | Action::Click => dirs.cache.join("packages"),
        Action::PlaceArchive => dirs.cache.join("archives"),
        Action::AndroidInstaller if cfg!(target_os = "android") => dirs.cache.join("apks"), // (not shown)
        Action::AiModel => dirs.cache.join("models"),                                       // (not shown)
        Action::AndroidApp => dirs.cache.join("apks"),                                      // (not shown)
        Action::NewSystem => crate::new_system::folder(&dirs.cache),
        _ => dirs.downloads.clone(),
    }
}

/// Throw away the parcels left from before: Crumpet Market closed (or was closed) while one was
/// being fetched or installed, and nothing carries those on. Done once, at the start,
/// before anything is fetched. Only Crumpet Market's own folders for them, and only files.
pub fn sweep_parcels(dirs: &Dirs) {
    click::sweep(Path::new(click::OPEN_TO_ALL), click::LEFT_BEHIND);
    for folder in ["bundles", "apks", "packages", "archives", "models", "systems"].map(|name| dirs.cache.join(name)) {
        // (not shown)
        for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            let file = entry.path();
            // (One the command line is fetching just now is not from before.)
            let coming = file.extension().is_some_and(|end| end == "part")
                && crumpet_fetch::http::being_fetched(&file.with_extension(""));
            // (Nor is one that is being installed just now, or the lock that says so.)
            let parcel = match file.extension().is_some_and(|end| end == "lock") {
                true => file.with_extension(""),
                false => file.clone(),
            };
            let in_use =
                crumpet_fetch::turn::lock_of(&parcel).exists() && crumpet_fetch::turn::Turn::now(&parcel).is_none();
            // (Nor half a model of the last week: installed again it goes on from there, which
            // for something of twenty gigabytes is the difference of an evening.)
            let kept = folder.ends_with("models") && age(&file).is_some_and(|age| age < 7 * 24 * 60 * 60); // (not shown)
                                                                                                           // (Crumpet OS's installer starts it again and removes it, too. Of somebody who did
                                                                                                           // neither for a month, it is gigabytes that are not needed.)
            let kept = kept || folder.ends_with("systems") && age(&file).is_some_and(|age| age < 30 * 24 * 60 * 60); // (not shown)
            if entry.file_type().is_ok_and(|kind| kind.is_file()) && !coming && !in_use && !kept {
                let _ = std::fs::remove_file(file);
            }
        }
    }
}

/// How many seconds ago a file was last written.
fn age(file: &Path) -> Option<u64> {
    std::fs::metadata(file).ok()?.modified().ok()?.elapsed().ok().map(|age| age.as_secs())
}

/// What a paused (or broken-off) download of this file has fetched so far: beside where
/// it is fetched to.
pub fn unfinished(plan: &InstallPlan, asset: &Asset, dirs: &Dirs) -> PathBuf {
    let folder = parcel_folder(plan, dirs);
    crumpet_fetch::http::resume_file(&staged_for(&folder, asset))
}

/// Throw that away, with what was kept about it: the person cancelled it.
pub fn discard_unfinished(plan: &InstallPlan, asset: &Asset, dirs: &Dirs) {
    let folder = parcel_folder(plan, dirs);
    crumpet_fetch::http::forget_resume(&staged_for(&folder, asset));
}

/// A name in `folder` that nothing has yet: `name` itself, or else "name (2).ext",
/// "name (3).ext" and so on, as a browser names a second download of one file.
pub(crate) fn free_name(folder: &Path, name: &str) -> PathBuf {
    name_not(folder, name, &|path| std::fs::symlink_metadata(path).is_ok())
}

/// The same, for whatever counts as `taken`.
fn name_not(folder: &Path, name: &str, taken: &dyn Fn(&Path) -> bool) -> PathBuf {
    let first = folder.join(name);
    if !taken(&first) {
        return first;
    }
    // "tool-1.0.tar.gz" is "tool-1.0 (2).tar.gz": the number goes before the ending,
    // which for an archive is two words long.
    let lower = name.to_ascii_lowercase();
    let long = [".pkg.tar.zst", ".pkg.tar.xz", ".tar.gz", ".tar.xz", ".tar.zst", ".tar.bz2"] // (not shown)
        .iter()
        .find(|ending| lower.ends_with(*ending) && lower.len() > ending.len());
    let at = match long {
        Some(ending) => Some(name.len() - ending.len()),
        None => name.rfind('.').filter(|at| *at > 0),
    };
    let (stem, ending) = match at {
        Some(at) => (&name[..at], &name[at..]),
        None => (name, ""),
    };
    (2..1000).map(|n| folder.join(format!("{stem} ({n}){ending}"))).find(|path| !taken(path)).unwrap_or(first)
}

#[cfg(test)]
mod tests;

/// How long a package kept for the person's answer is used instead of a new download.
const KEPT_FOR: std::time::Duration = std::time::Duration::from_secs(60 * 60);

/// Where a package downloaded from `asset`'s address is kept while the person is asked
/// about it: in its own folder (only the person may read it), by its address.
fn kept_package(folder: &Path, asset: &Asset) -> PathBuf {
    use sha2::Digest;
    let named = hex(&sha2::Sha256::digest(asset.url.as_bytes()));
    folder.join(format!(".kept-{}", &named[..16])) // (not shown)
}

/// Bytes as lower-case hexadecimal, as checksums are written.
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The SHA-256 of a file on the disk, as a download's is given.
pub(crate) fn sha256_of(file: &Path) -> Result<String> {
    digest_of::<sha2::Sha256>(file)
}

/// Its SHA-512.
fn sha512_of(file: &Path) -> Result<String> {
    digest_of::<sha2::Sha512>(file)
}

fn digest_of<D: sha2::Digest>(file: &Path) -> Result<String> {
    use std::io::Read;
    let mut hasher = D::new();
    let mut reading = std::fs::File::open(file)?;
    let mut buffer = vec![0u8; 1 << 16];
    loop {
        let n = reading.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        hasher.update(&buffer[..n]);
    }
    Ok(hex(&hasher.finalize()))
}

/// Keep the downloaded package `file` for the person's answer.
fn keep_package(folder: &Path, asset: &Asset, file: &Path) {
    let kept = kept_package(folder, asset);
    if std::fs::rename(file, &kept).is_err() {
        let _ = std::fs::remove_file(file);
    }
}

/// Put a package kept for `asset` where its download would go, if one was kept within
/// the hour. Whether it was.
fn take_kept_package(folder: &Path, asset: &Asset, staged: &Path) -> bool {
    let kept = kept_package(folder, asset);
    let fresh = std::fs::metadata(&kept)
        .and_then(|meta| meta.modified())
        .is_ok_and(|when| when.elapsed().is_ok_and(|age| age < KEPT_FOR));
    if !fresh {
        let _ = std::fs::remove_file(&kept);
        return false;
    }
    std::fs::rename(&kept, staged).is_ok()
}
