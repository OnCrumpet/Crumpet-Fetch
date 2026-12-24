//! Running Flatpak, reading its progress, and knowing which apps it has installed.

use super::launch::run_watched;
use crumpet_fetch::dirs::Dirs;
use crumpet_fetch::error::Result;
use crumpet_fetch::source::flatpaks;
use std::path::PathBuf;

/// Run Flatpak and wait for it, giving up (and stopping it) when `keep_going` says so.
/// How far it has got is read from what it prints and passed on in thousandths.
pub fn run_flatpak(dirs: &Dirs, args: &[&str], keep_going: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<()> {
    run_watched(&dirs.flatpak, args, "Flatpak", Some(flatpak_progress), keep_going)
}

/// Where Flathub's own description of itself is, which `flatpak remote-add` reads.
pub const FLATHUB_REPO: &str = "https://dl.flathub.org/repo/flathub.flatpakrepo";

/// Add Flathub for everyone on this device, as Flathub's own set-up page says to:
/// where Flatpak was just installed it has no source of apps at all (Debian's has
/// none; Fedora's has only Fedora's own). Asking twice changes nothing. Flatpak asks
/// for the password itself, through polkit, where one is needed.
pub fn add_flathub(dirs: &Dirs) -> Result<()> {
    let said = std::process::Command::new(&dirs.flatpak)
        .args(["remote-add", "--if-not-exists", "flathub", FLATHUB_REPO])
        .stdin(std::process::Stdio::null())
        .output();
    match said {
        Ok(out) if out.status.success() => Ok(()),
        Ok(out) => {
            let tool = String::from_utf8_lossy(&out.stderr);
            let last = tool.lines().rev().find(|line| !line.trim().is_empty()).unwrap_or("").trim().to_string();
            Err(crumpet_fetch::told::Told::new("Flathub could not be added.")
                .detail(format!("Flatpak said: {last}"))
                .action(crumpet_fetch::told::Action::TryAgain)
                .into())
        }
        Err(e) => Err(crumpet_fetch::told::Told::new("Flathub could not be added.")
            .detail(format!("Flatpak could not be started: {e}"))
            .action(crumpet_fetch::told::Action::TryAgain)
            .into()),
    }
}

/// Run Flatpak for one answer, and give back what it printed when that was a refusal.
fn told_by_flatpak(dirs: &Dirs, args: &[&str]) -> std::result::Result<(), String> {
    let mut command = std::process::Command::new(&dirs.flatpak);
    say_it_in_english(&mut command);
    // (With nobody to answer, whatever it asks is taken as "no".)
    match command.args(args).stdin(std::process::Stdio::null()).output() {
        Ok(out) if out.status.success() => Ok(()),
        Ok(out) => {
            let tool = String::from_utf8_lossy(&out.stderr);
            Err(tool.lines().rev().find(|line| !line.trim().is_empty()).unwrap_or("").trim().to_string())
        }
        Err(e) => Err(e.to_string()),
    }
}

/// Tell Flatpak of a store the person agreed to add, for them alone: no password.
/// `described` is what they were shown (see `crumpet_fetch::source::flatpaks`), and
/// nothing else of the store's file is passed on. Then its catalog is fetched, so that
/// its apps are there to be found.
/// [Tried with Flathub Beta and Flatpak 1.14.6 on 2026-12-24: about two seconds.]
pub fn add_store(dirs: &Dirs, described: &flatpaks::Described) -> Result<flatpaks::Added> {
    let failed = |why: String| -> crumpet_fetch::Error {
        crumpet_fetch::told::Told::new("The store could not be added.")
            .detail(format!("Flatpak said: {why}"))
            .action(crumpet_fetch::told::Action::TryAgain)
            .into()
    };
    // One this person's Flatpak has already, under whatever name, is taken as it is.
    // (Its key is Flatpak's own to keep. A place of another key cannot pass for it:
    // what it sends would fail Flatpak's check.)
    let theirs = dirs.flatpak_roots.last().map(|root| flatpaks::remotes(root)).unwrap_or_default();
    let known = theirs.into_iter().find(|remote| remote.address.trim_end_matches('/') == described.address);
    let mut added = described.accept(&dirs.flatpak_roots);
    match known.filter(|known| flatpaks::valid_remote(&known.name)) {
        Some(known) => added.remote = known.name,
        None => {
            let file = dirs.cache.join(format!("{}.flatpakrepo", added.remote));
            std::fs::create_dir_all(&dirs.cache)?;
            std::fs::write(&file, described.written())?;
            let path = file.display().to_string();
            let said = told_by_flatpak(dirs, &["remote-add", "--user", "--from", &added.remote, &path]);
            let _ = std::fs::remove_file(&file);
            said.map_err(failed)?;
        }
    }
    if !flatpaks::refresh(&dirs.flatpak, &added.remote) {
        let _ = told_by_flatpak(dirs, &["remote-delete", "--user", &added.remote]);
        return Err(crumpet_fetch::told::Told::new("The store could not be added.")
            .detail("Its list of apps could not be fetched, or was not signed with the store's own key.")
            .action(crumpet_fetch::told::Action::TryAgain)
            .into());
    }
    Ok(added)
}

/// Have Flatpak forget a store. `false` where it keeps it, because an app from it is
/// still installed: the app would get no more updates otherwise. Crumpet Market stops
/// showing the store's apps either way.
pub fn remove_store(dirs: &Dirs, remote: &str) -> bool {
    flatpaks::valid_remote(remote) && told_by_flatpak(dirs, &["remote-delete", "--user", remote]).is_ok()
}

/// Install an app from a store the person added, for them alone. What it needs to run
/// is often on Flathub only, and Flatpak looks for that only among the places this
/// person's own installation knows: where it finds none, Flathub is added there, and
/// it is tried once more.
/// [Seen with Flatpak 1.14.6 on 2026-12-24: "requires the runtime … which was not
/// found", and the same install going through once Flathub was there.]
pub(super) fn install_from_store(
    dirs: &Dirs,
    remote: &str,
    what: &str,
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<()> {
    let args = ["install", "--user", "--assumeyes", "--or-update", remote, what];
    let done = run_flatpak(dirs, &args, progress);
    let no_runtime = "requires the runtime"; // (not shown)
    if !done.as_ref().is_err_and(|e| e.told("").detail.contains(no_runtime)) {
        return done;
    }
    super::journal::note("What it runs on is not in that store. Looking on Flathub."); // (not shown)
    if told_by_flatpak(dirs, &["remote-add", "--user", "--if-not-exists", "flathub", FLATHUB_REPO]).is_err() {
        return done;
    }
    run_flatpak(dirs, &args, progress)
}

/// Turn Flathub on where the system ships it turned off (Fedora), as its own
/// settings do: `fedora-third-party enable`, which turns on the rest of its
/// third-party sources too, where the system has it; else Flatpak is told to. Both
/// with the system's password.
/// [The two commands as Fedora documents them; run here only with stand-ins.]
pub fn turn_on_flathub(dirs: &Dirs) -> Result<()> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let fedora = std::env::split_paths(&path).any(|folder| folder.join("fedora-third-party").is_file());
    let args: Vec<&str> = match fedora {
        true => vec!["fedora-third-party", "enable"],
        false => vec!["flatpak", "remote-modify", "--enable", "flathub"],
    };
    super::launch::run_program(&dirs.elevate, &args, args[0], &mut |_, _| true)
}

/// Have Flatpak say what it says in English, for its words are read here: how far it
/// has got, and why it stopped. Only its messages: Flatpak also goes by the person's
/// language to choose which translations to fetch with an app installed for them alone,
/// and with `LC_ALL` set to English it fetches every language there is.
/// [Both seen with Flatpak 1.14.6 on 2026-12-24, on a system in Chinese.]
pub(crate) fn say_it_in_english(command: &mut std::process::Command) {
    messages_in_english(command, std::env::var_os("LC_ALL"));
}

/// [`say_it_in_english`], for a person whose `LC_ALL` is this. It goes over
/// `LC_MESSAGES`, so where it is set, the language in it is passed on as `LANG`.
pub(super) fn messages_in_english(command: &mut std::process::Command, all: Option<std::ffi::OsString>) {
    if let Some(all) = all.filter(|all| !all.is_empty()) {
        command.env("LANG", all);
    }
    command.env_remove("LC_ALL").env("LC_MESSAGES", "C");
}

/// How far a Flatpak install has got, in thousandths, from a line it prints as it
/// goes: "Installing 2/5… ████  47%  30.9 MB/s" is the second of five things (the
/// app and what it needs), 47% fetched. Where there is only one thing to install it is
/// not counted: "Installing… ████  47%".
pub fn flatpak_progress(line: &str) -> Option<u64> {
    let rest = ["Installing", "Updating"].iter().find_map(|start| line.trim_start().strip_prefix(start))?;
    let (at, of): (u64, u64) = match rest.strip_prefix(' ') {
        Some(rest) => {
            let count: String = rest.chars().take_while(|c| c.is_ascii_digit() || *c == '/').collect();
            let (at, of) = count.split_once('/')?;
            (at.parse().ok()?, of.parse().ok()?)
        }
        // (Where the system's letters have no "…", a "?" or dots are printed for it.)
        None if rest.starts_with(['…', '.', '?']) => (1, 1),
        None => return None,
    };
    if at == 0 || of == 0 || at > of {
        return None;
    }
    let percent = rest
        .split('%')
        .next()
        .filter(|_| rest.contains('%'))
        .map(|before| before.chars().rev().take_while(|c| c.is_ascii_digit()).collect::<Vec<_>>())
        .and_then(|digits| digits.into_iter().rev().collect::<String>().parse::<u64>().ok())
        .unwrap_or(0)
        .min(100);
    // Never quite full while it is still working: the last step is not fetching.
    Some((((at - 1) * 1000 + percent * 10) / of).min(990))
}

/// The versions of one add-on a listing of a remote holds, for one processor: the
/// last part of each `runtime/<id>/<arch>/<version>` line.
pub fn versions_listed(listing: &str, id: &str, arch: &str) -> Vec<String> {
    let start = format!("runtime/{id}/{arch}/");
    let mut found: Vec<String> = listing
        .lines()
        .filter_map(|line| line.trim().strip_prefix(&start))
        .filter(|version| {
            !version.is_empty() && version.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
        })
        .map(str::to_string)
        .collect();
    found.dedup();
    found
}

/// The app an add-on says it is for, in its own description (`flatpak remote-info
/// --show-metadata`): the `ref=` under `[ExtensionOf]`.
pub fn extension_of(metadata: &str) -> Option<String> {
    let mut inside = false;
    for line in metadata.lines().map(str::trim) {
        if line.starts_with('[') {
            inside = line == "[ExtensionOf]";
        } else if inside {
            if let Some(said) = line.strip_prefix("ref=") {
                let ok = said.starts_with("app/")
                    && said.chars().all(|c| c.is_ascii_alphanumeric() || "._-/".contains(c))
                    && !said.contains("..");
                return ok.then(|| said.to_string());
            }
        }
    }
    None
}

/// The versions of an add-on an app takes, as the app's own description says: under
/// the `[Extension <point>]` whose point the add-on's name is or begins with,
/// `version=` (one) or `versions=` (several, with `;` between).
pub fn versions_wanted(metadata: &str, id: &str) -> Vec<String> {
    let mut inside = false;
    let mut wanted = Vec::new();
    for line in metadata.lines().map(str::trim) {
        if let Some(point) = line.strip_prefix("[Extension ").and_then(|rest| rest.strip_suffix(']')) {
            inside = id == point || id.strip_prefix(point).is_some_and(|rest| rest.starts_with('.'));
        } else if line.starts_with('[') {
            inside = false;
        } else if inside {
            if let Some(said) = line.strip_prefix("versions=").or_else(|| line.strip_prefix("version=")) {
                wanted.extend(said.split(';').map(str::trim).filter(|v| !v.is_empty()).map(str::to_string));
            }
        }
    }
    wanted
}

/// Which of an add-on's versions to install: the one its app takes, when there is
/// one; else the newest (the app may be behind what Flathub says of it, and an add-on
/// nothing takes does no harm). "stable" counts as newest; else by the numbers in
/// the name, so that "25.08" is after "9.08".
pub fn version_to_install(wanted: &[String], there: &[String]) -> Option<String> {
    if let Some(taken) = wanted.iter().find(|version| there.contains(version)) {
        return Some(taken.clone());
    }
    let numbers = |version: &str| -> Vec<u64> {
        version.split(|c: char| !c.is_ascii_digit()).filter_map(|part| part.parse().ok()).collect()
    };
    there.iter().max_by_key(|version| (version.as_str() == "stable", numbers(version), (*version).clone())).cloned()
}

/// The full name of the version of an add-on to install, for an add-on Flathub has
/// in several: Flatpak will not choose between them unasked. Asked of Flatpak
/// itself: what the remote has of it, which app it is for, and which version that
/// app takes. `None` where any of that cannot be had, or it has no versions at all.
/// [Tried for real on 2026-12-05 with com.visualstudio.code.tool.fish, in six versions.]
pub fn add_on_to_install(dirs: &Dirs, id: &str) -> Option<String> {
    if !flatpak_app_id_ok(id) {
        return None;
    }
    let says = |args: &[&str]| -> Option<String> {
        let out = std::process::Command::new(&dirs.flatpak)
            .args(args)
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output()
            .ok()?;
        out.status.success().then(|| String::from_utf8_lossy(&out.stdout).to_string())
    };
    let arch = says(&["--default-arch"])?.trim().to_string();
    let there = versions_listed(&says(&["remote-ls", "flathub", "--all", "--columns=ref"])?, id, &arch); // (not shown)
    let named = |version: &str| format!("runtime/{id}/{arch}/{version}");
    let newest = version_to_install(&[], &there)?;
    let wanted = says(&["remote-info", "--show-metadata", "flathub", &named(&newest)]) // (not shown)
        .and_then(|metadata| extension_of(&metadata))
        .and_then(|app| says(&["remote-info", "--show-metadata", "flathub", &app])) // (not shown)
        .map(|metadata| versions_wanted(&metadata, id))
        .unwrap_or_default();
    version_to_install(&wanted, &there).map(|version| named(&version))
}

/// Is this a name Flatpak would give an app: `org.example.App`, nothing that could be
/// taken for an option or a path?
pub fn flatpak_app_id_ok(id: &str) -> bool {
    id.len() <= 255
        && id.split('.').count() >= 2
        && id.split('.').all(|part| {
            !part.is_empty()
                && !part.starts_with('-')
                && part.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        })
}

/// The app Flatpak said it was installing: the id out of `app/<id>/<arch>/<branch>`.
pub(super) fn flatpak_app_named(said: &str) -> Option<String> {
    said.split_whitespace()
        .filter_map(|word| word.strip_prefix("app/"))
        .filter_map(|rest| rest.split('/').next())
        .find(|id| flatpak_app_id_ok(id))
        .map(str::to_string)
}

/// The Flatpak apps on the device, by id.
pub(super) fn flatpak_app_ids(roots: &[PathBuf]) -> Vec<String> {
    let mut ids = Vec::new();
    for root in roots {
        let Ok(entries) = std::fs::read_dir(root.join("app")) else { continue };
        ids.extend(entries.flatten().map(|e| e.file_name().to_string_lossy().to_string()));
    }
    ids
}

/// Is this Flatpak app on the device, in any of Flatpak's installations?
pub fn flatpak_app_installed(dirs: &Dirs, id: &str) -> bool {
    flatpak_app_id_ok(id) && dirs.flatpak_roots.iter().any(|root| root.join("app").join(id).is_dir())
}
