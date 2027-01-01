//! Running Flatpak, reading its progress, and knowing which apps it has installed.

use super::bundle;
use super::launch::{not_while_busy, run_program_said, run_watched};
use super::{free_name, journal};
use crumpet_fetch::dirs::Dirs;
use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::source::flatpaks;
use std::path::Path;

/// Run Flatpak and wait for it, giving up (and stopping it) when `keep_going` says so.
/// How far it has got is read from what it prints and passed on in thousandths.
pub fn run_flatpak(dirs: &Dirs, args: &[&str], keep_going: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<()> {
    let mut told = false;
    run_watched(&dirs.flatpak, args, "Flatpak", Some(flatpak_progress), &mut |done, of| {
        // All of it has come down, and is being put in place: for a large runtime that
        // takes minutes, in which a page went on saying "Downloading 99%".
        if done == ALL_FETCHED && !told {
            told = true;
            super::stage::on(super::stage::Stage::Installing);
        }
        keep_going(done, of)
    })
}

/// How far, in thousandths, a Flatpak install is once nothing is left to fetch. Never
/// quite full, for it is still working.
const ALL_FETCHED: u64 = 990;

/// Where Flathub's own description of itself is, which `flatpak remote-add` reads.
pub const FLATHUB_REPO: &str = "https://dl.flathub.org/repo/flathub.flatpakrepo";

/// Add Flathub for everyone on this device, as Flathub's own set-up page says to:
/// where Flatpak was just installed it has no source of apps at all (Debian's has
/// none; Fedora's has only Fedora's own). Asking twice changes nothing. Flatpak asks
/// for the password itself, through polkit, where one is needed.
pub fn add_flathub(dirs: &Dirs) -> Result<()> {
    let mut command = std::process::Command::new(&dirs.flatpak);
    say_it_in_english(&mut command);
    let said = command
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
/// its apps are there to be found. Where that fails, only what was added here is undone.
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
    let mut ours = Ours::read(dirs);
    match known.filter(|known| flatpaks::valid_remote(&known.name)) {
        Some(known) if known.unchecked => {
            return Err(crumpet_fetch::told::Told::new("The store could not be added.")
                .detail(format!(
                    "Flatpak has this store already, as {}, and was told not to check what comes from it. Remove it \
                     from Flatpak first, then add it again.",
                    known.name
                ))
                .into())
        }
        Some(known) => {
            added.remote = known.name;
            added.was_here = !ours.has(&added);
        }
        None => {
            let file = dirs.cache.join(format!("{}.flatpakrepo", added.remote));
            std::fs::create_dir_all(&dirs.cache)?;
            std::fs::write(&file, described.written())?;
            let path = file.display().to_string();
            // (First: cut off in between, it is still known whose it is.)
            ours.set(&added, true)?;
            // After Flathub where Flatpak looks for what an app runs on: both may have it
            // under one name, and other apps then run on it too. (An app's own store comes
            // before other added ones. Left out of it altogether, with --no-use-for-deps,
            // one app that needs its store's own runtime stops `flatpak update` for all.)
            let args = ["remote-add", "--user", "--prio=0", "--from", &added.remote, &path];
            let said = told_by_flatpak(dirs, &args);
            if said.is_err() {
                let _ = ours.set(&added, false);
            }
            let _ = std::fs::remove_file(&file);
            said.map_err(failed)?;
        }
    }
    if !flatpaks::refresh(&dirs.flatpak, &added.remote) {
        remove_store(dirs, &added);
        return Err(crumpet_fetch::told::Told::new("The store could not be added.")
            .detail("Its list of apps could not be fetched, or was not signed with the store's own key.")
            .action(crumpet_fetch::told::Action::TryAgain)
            .into());
    }
    Ok(added)
}

/// The stores Flatpak was told of here, as `<config>/flatpak-stores.json` has them, so
/// that one which had to stay, and is added again later, is not taken for the person's.
#[derive(Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Ours {
    #[serde(skip)]
    file: std::path::PathBuf,
    /// Flatpak's name for each, and its address.
    stores: Vec<(String, String)>,
}

impl Ours {
    fn read(dirs: &Dirs) -> Ours {
        let file = dirs.config.join("flatpak-stores.json");
        let kept = std::fs::read(&file).ok().and_then(|text| serde_json::from_slice::<Ours>(&text).ok());
        Ours { file, ..kept.unwrap_or_default() }
    }

    fn has(&self, added: &flatpaks::Added) -> bool {
        self.stores.iter().any(|(remote, address)| *remote == added.remote && *address == added.address)
    }

    fn set(&mut self, added: &flatpaks::Added, ours: bool) -> Result<()> {
        if self.has(added) == ours {
            return Ok(());
        }
        self.stores.retain(|(remote, _)| *remote != added.remote);
        if ours {
            self.stores.push((added.remote.clone(), added.address.clone()));
        }
        crumpet_fetch::library::write_private(&self.file, &serde_json::to_vec_pretty(self)?)
    }
}

/// What became of a store in Flatpak when the person took it out of Crumpet Market, which
/// stops showing its apps in any case.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Removed {
    /// Flatpak has forgotten it.
    Gone,
    /// Flatpak keeps it, because an app from it is still installed: the app would get no
    /// more updates otherwise.
    InUse,
    /// Flatpak keeps it, because what its apps ran on is still installed, though none of
    /// them is. `flatpak uninstall --unused` takes that off, once no other app runs on it.
    Leftovers,
    /// Flatpak knew it before it was added here, and nothing was changed.
    WasThere,
    /// Flatpak did not take it out, or could not be asked.
    Failed,
}

/// Have Flatpak forget a store that was added with [`add_store`].
pub fn remove_store(dirs: &Dirs, added: &flatpaks::Added) -> Removed {
    if added.was_here {
        return Removed::WasThere;
    }
    if !flatpaks::valid_remote(&added.remote) {
        return Removed::Failed;
    }
    let deleted = told_by_flatpak(dirs, &["remote-delete", "--user", &added.remote]).is_ok();
    let column = |args: &[&str]| -> Option<bool> {
        says(dirs, args).map(|said| said.lines().any(|line| line.trim() == added.remote))
    };
    // (Why it was not: by what there is, not by Flatpak's words. It may be gone already.)
    let left = |deleted: bool| match deleted {
        true => Some(false),
        false => column(&["remotes", "--user", "--show-disabled", "--columns=name"]),
    };
    if left(deleted) == Some(false) {
        let _ = Ours::read(dirs).set(added, false);
        return Removed::Gone;
    }
    let from_it = |kind: &str| column(&["list", "--user", kind, "--columns=origin"]) == Some(true);
    match (from_it("--app"), from_it("--runtime")) {
        (true, _) => Removed::InUse,
        (false, true) => Removed::Leftovers,
        (false, false) => Removed::Failed,
    }
}

/// Install an app from a store the person added, for them alone. What it needs to run
/// is often on Flathub only, and Flatpak looks for that only among the places this
/// person's own installation knows. So Flathub is added there first, where it is not yet.
/// [Run with Flatpak 1.14.6 on 2026-12-25: an app and its runtime from Flathub's beta
/// store, with another store there. That a runtime Flathub has comes from there: by hand,
/// with made-up stores.]
pub(super) fn install_from_store(
    dirs: &Dirs,
    remote: &str,
    what: &str,
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<()> {
    // As for a downloaded file: not while a source of theirs is taken for Flathub and is not.
    match remote_address(dirs, "--user", "flathub") {
        Some(at) if is_its_own_address("flathub", &at) => {}
        Some(other) => return Err(not_the_real("flathub", &other)),
        None => {
            let add = ["remote-add", "--user", "--if-not-exists", "flathub", FLATHUB_REPO];
            if let Err(why) = told_by_flatpak(dirs, &add) {
                super::journal::note(format!("Going on without Flathub: {why}"));
                // (not shown)
            }
        }
    }
    // Flatpak takes a runtime from wherever it finds one, the next place where Flathub does
    // not answer. Where that could be another store, it is told which one to take it from.
    let remotes = says(dirs, &["remotes", "--user", "--columns=name"]); // (not shown)
    let has = |place: &str| remotes.as_ref().is_none_or(|all| all.lines().any(|name| name.trim() == place));
    let another = |all: &String| all.lines().any(|name| !["", "flathub", remote].contains(&name.trim()));
    if remotes.as_ref().is_none_or(another) {
        // (One the person turned off is not in that list, and not asked. One that isn't
        // there at all could not be added.)
        let on = has("flathub") || remote_address(dirs, "--user", "flathub").is_none();
        install_runtime(dirs, remote, what, on, progress)?;
    }
    run_flatpak(dirs, &["install", "--user", "--assumeyes", "--or-update", remote, what], progress)
}

/// Install what an app from an added store runs on, unless it is here: from Flathub, or
/// from that store itself where Flathub is off or does not have it. From nowhere else, and not
/// while it isn't known whether Flathub has it.
fn install_runtime(
    dirs: &Dirs,
    remote: &str,
    what: &str,
    flathub: bool,
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<()> {
    let unread = |place: &str| {
        crumpet_fetch::told::Told::new(format!("{place} could not be read."))
            .detail("What this app needs to run is looked for there.")
            .action(crumpet_fetch::told::Action::TryAgain)
    };
    let Some(what) = goes_by(dirs, remote, what) else { return Err(unread(remote).into()) };
    let named = says(dirs, &["remote-info", "--user", "--show-runtime", remote, &what]); // (not shown)
    let runtime = named.and_then(|said| a_ref("runtime/", said.trim())); // (not shown)
    let Some(runtime) = runtime else { return Err(unread(remote).into()) };
    if says(dirs, &["info", &runtime]).is_some() {
        return Ok(());
    }
    let list = || says(dirs, &["remote-ls", "--user", "flathub", "--all", "--columns=ref"]); // (not shown)
    let all = if flathub { list().filter(|all| !all.trim().is_empty()) } else { Some(String::new()) };
    let Some(all) = all else { return Err(unread("Flathub").into()) };
    // (Some of Flatpak's lists have the word in front, and some don't.)
    let is_it = |line: &str| line.trim().trim_start_matches("runtime/") == runtime.trim_start_matches("runtime/"); // (not shown)
    let from = if all.lines().any(is_it) { "flathub" } else { remote };
    // (Not pinned, which would keep it when nothing runs on it any more.)
    let args = ["install", "--user", "--no-auto-pin", "--assumeyes", "--or-update", from, &runtime];
    run_flatpak(dirs, &args, progress)?;
    // (Flatpak takes one that was renamed under its new name, and the app still asks for
    // the old one.)
    match says(dirs, &["info", &runtime]) {
        Some(_) => Ok(()),
        None => Err(crumpet_fetch::told::Told::new("What this app needs to run could not be installed.")
            .detail(format!("{from} no longer has {runtime}."))
            .into()),
    }
}

/// The name an app goes by in a store now. Flatpak installs the new one by itself where a
/// store says that an app has another name since, and that may run on something else.
fn goes_by(dirs: &Dirs, remote: &str, what: &str) -> Option<String> {
    let mut what = what.to_string();
    for _ in 0..5 {
        let said = says(dirs, &["remote-info", "--user", remote, &what])?; // (not shown)
        let new = said.lines().find_map(|line| line.trim().strip_prefix("End-of-life-rebase:")); // (not shown)
        let Some(new) = new else { return Some(what) };
        what = a_ref("app/", new.trim())?; // (not shown)
    }
    None
}

/// `runtime/org.example.Platform/x86_64/1`, also where Flatpak leaves out the kind.
fn a_ref(kind: &str, said: &str) -> Option<String> {
    let name = said.strip_prefix(kind).unwrap_or(said);
    let parts: Vec<&str> = name.split('/').collect();
    let plain = |part: &&str| {
        !part.is_empty()
            && !part.starts_with(['-', '.'])
            && part.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
    };
    (parts.len() == 3 && parts.iter().all(plain)).then(|| [kind, name].concat())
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
    // (Flatpak stands at 99% or at 100% while it puts the last thing in place.)
    if at == of && percent >= 99 {
        return Some(ALL_FETCHED);
    }
    Some((((at - 1) * 1000 + percent * 10) / of).min(ALL_FETCHED - 1))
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
    let says = |args: &[&str]| says(dirs, args);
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

/// What Flatpak answers to a question that changes nothing; `None` where it cannot.
fn says(dirs: &Dirs, args: &[&str]) -> Option<String> {
    let mut command = std::process::Command::new(&dirs.flatpak);
    say_it_in_english(&mut command);
    command.args(args).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    let out = not_while_busy(|| command.output()).ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).to_string())
}

/// Where the remote of this name gets its apps from, in the person's own Flatpak
/// sources (`--user`) or the system's (`--system`); `None` where there is no such one.
/// One turned off is listed too: Flatpak counts it when it looks for a name.
fn remote_address(dirs: &Dirs, scope: &str, remote: &str) -> Option<String> {
    let listing = says(dirs, &["remotes", scope, "--show-disabled", "--columns=name,url"])?;
    listing.lines().find_map(|line| {
        let mut columns = line.split('\t').map(str::trim);
        (columns.next() == Some(remote)).then(|| columns.next().unwrap_or_default().to_string())
    })
}

/// Is this where the remote of this name really gets its apps from? The name alone
/// says nothing: Flatpak names a source after the file that described it, and anyone
/// can call a file `flathub.flatpakrepo`.
pub(super) fn is_its_own_address(remote: &str, address: &str) -> bool {
    let starts: &[&str] = match remote {
        // (And the copies of it that two universities in China keep, which people there are
        // told to point it to: Flathub itself is slow to reach from there. The apps are
        // still checked against Flathub's key.)
        "flathub" => &[
            "https://dl.flathub.org/",
            "https://flathub.org/",
            "https://mirrors.ustc.edu.cn/flathub", // (not shown)
            "https://mirror.sjtu.edu.cn/flathub",  // (not shown)
        ],
        "fedora" => &["oci+https://registry.fedoraproject.org"], // (not shown)
        _ => return false,
    };
    starts.iter().any(|start| {
        // (To the end of the host's name: not "registry.fedoraproject.org.example".)
        address.strip_prefix(start).is_some_and(|rest| start.ends_with('/') || rest.is_empty() || rest.starts_with('/'))
    })
}

/// Whose source of this name to install from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Place {
    /// Flatpak finds it. Where it asks which of several, never the person's own: that
    /// there is a real one is not known.
    Any,
    /// The same, and the person's own is there and is the real one.
    AnyOrOwn,
    /// The system's: the person's own is something else by that name.
    System,
}

/// Look at the person's own source called `remote` before anything is installed from
/// that name. One that points elsewhere is not used: the system's is, or, where there
/// is none, the person is told. Where nobody has Flathub yet, it is added.
pub(super) fn place_for(dirs: &Dirs, remote: &str) -> Result<Place> {
    match remote_address(dirs, "--user", remote) {
        None if remote == "flathub" && is_nowhere(dirs, remote) => flathub_added(dirs),
        None => Ok(Place::Any),
        Some(address) if is_its_own_address(remote, &address) => Ok(Place::AnyOrOwn),
        Some(address) => {
            journal::note(format!("The person's own source {remote} points to {address}: not used")); // (not shown)
            match remote_address(dirs, "--system", remote) {
                Some(_) => Ok(Place::System),
                None => Err(not_the_real(remote, &address)),
            }
        }
    }
}

/// Is there no source of this name anywhere on this device, turned off or not? Only where
/// Flatpak could say what there is.
fn is_nowhere(dirs: &Dirs, remote: &str) -> bool {
    let all = says(dirs, &["remotes", "--show-disabled", "--columns=name"]); // (not shown)
    all.is_some_and(|all| all.lines().all(|name| name.trim() != remote))
}

/// Add Flathub: Flatpak alone knows of no apps at all (Arch's and Debian's come so). For
/// everyone, as Flathub's own set-up page says to; where that is refused, or there is nothing
/// that could ask for the password, for this person alone, which needs none.
/// [Seen with Flatpak 1.18.6 on Arch, 2026-12-30: "No remote refs found for ‘flathub’".]
fn flathub_added(dirs: &Dirs) -> Result<Place> {
    let Err(why) = add_flathub(dirs) else { return Ok(Place::Any) };
    journal::note(format!("{} Adding it for this person alone.", why.told("").detail)); // (not shown)
    match told_by_flatpak(dirs, &["remote-add", "--user", "--if-not-exists", "flathub", FLATHUB_REPO]) {
        Ok(()) => Ok(Place::AnyOrOwn),
        Err(_) => Err(why),
    }
}

fn not_the_real(remote: &str, address: &str) -> Error {
    let name = if remote == "fedora" { "Fedora" } else { "Flathub" };
    crate::said::not_the_real_source(name, remote, address)
}

/// What to pass among the `accepted` of `execute_accepting` for a downloaded Flatpak
/// file: this Flatpak app is what the library's entry being installed has already, so
/// the file is a new version of it.
pub fn holds(id: &str) -> String {
    format!("flatpak-held:{id}") // (not shown)
}

/// The same, where the person was asked and said that the file may take the place of
/// the app of that id (see `told::Action::AllowReplacing`). For this one install.
pub fn may_replace(id: &str) -> String {
    format!("flatpak-replace:{id}") // (not shown)
}

/// The app of this id on the device that a downloaded file would take the place of, by
/// the name the person knows it by. `None` where there is none, or where it is this
/// library entry's own (`held`): what comes from a file is always installed for this
/// person alone, so one that is there for everyone came from somewhere else.
fn in_the_way(dirs: &Dirs, id: &str, held: bool) -> Option<String> {
    let listing = says(dirs, &["list", "--app", "--columns=application,installation,name"]).unwrap_or_default(); // (not shown)
    let listed: Vec<(&str, &str)> = listing
        .lines()
        .filter_map(|line| {
            let mut columns = line.split('\t').map(str::trim);
            (columns.next() == Some(id))
                .then(|| (columns.next().unwrap_or_default(), columns.next().unwrap_or_default()))
        })
        .collect();
    let there = !listed.is_empty() || flatpak_app_installed(dirs, id);
    let ours = held && (listed.is_empty() || listed.iter().any(|(scope, _)| *scope == "user"));
    if !there || ours {
        return None;
    }
    let menu = crumpet_fetch::source::flathub::installed_apps(&dirs.flatpak_roots);
    let name = menu.into_iter().find(|(known, _)| known == id).map(|(_, name)| name);
    let listed = || listed.iter().map(|(_, name)| name.to_string()).find(|name| !name.is_empty());
    Some(name.or_else(listed).unwrap_or_else(|| id.to_string()))
}

/// Take the app of this id off the device, and wait until Flatpak has. `from_file` is
/// that it came from a downloaded file: that copy is this person's own, and one that is
/// there for everyone stays. Any other is Flathub's (or Fedora's), wherever it is, and a
/// copy from elsewhere stays, and always one from a store the person `added` (see
/// [`uninstall_from_store`]). Flatpak is always told which: with two there it asks, and
/// with nobody to answer it removes nothing.
pub fn uninstall_flatpak(dirs: &Dirs, id: &str, from_file: bool, added: &[flatpaks::Added]) -> Result<()> {
    if !flatpak_app_id_ok(id) {
        return Err(Error::Unsupported(format!("\"{id}\" is not a Flatpak app")));
    }
    for (scope, named) in copies_of(dirs, id, from_file, added) {
        let mut args = vec!["uninstall", "--noninteractive", "--assumeyes"];
        args.extend(scope.as_deref());
        args.push(&named);
        run_flatpak(dirs, &args, &mut |_, _| true).map_err(crate::said::for_removal)?;
    }
    Ok(())
}

/// Take off the copy of an app that came from a store the person added, by Flatpak's
/// name for that store, and wait until Flatpak has. It is always this person's own
/// (see `install_from_store`). A copy from Flathub or from a file stays, also where
/// it is the only one there: the person asked for the store's. `false`: the store's was
/// not there, and nothing was taken off.
pub fn uninstall_from_store(dirs: &Dirs, remote: &str, id: &str) -> Result<bool> {
    if !flatpak_app_id_ok(id) {
        return Err(Error::Unsupported(format!("\"{id}\" is not a Flatpak app")));
    }
    let there = copies(dirs, id);
    let theirs = |copy: &&Copy| copy.scope == "user" && copy.origin == remote; // (not shown)
    let mut named: Vec<String> = there.iter().filter(theirs).map(|copy| copy.named(id)).collect();
    if there.is_empty() {
        // Nothing could be listed: Flatpak says itself whether it is there.
        named.push(id.to_string());
    }
    for name in &named {
        let args = ["uninstall", "--noninteractive", "--assumeyes", "--user", name];
        run_flatpak(dirs, &args, &mut |_, _| true).map_err(crate::said::for_removal)?;
    }
    Ok(!named.is_empty())
}

/// One installed copy of an app, as Flatpak lists it.
struct Copy {
    /// `user`, `system` or another installation's name.
    scope: String,
    /// Flatpak's name for the source it came from.
    origin: String,
    branch: String,
}

impl Copy {
    /// By its branch, since the same person can have two.
    fn named(&self, id: &str) -> String {
        if self.branch.is_empty() {
            id.to_string()
        } else {
            format!("{id}//{}", self.branch)
        }
    }
}

/// Every copy of this app there is. Empty too where Flatpak could not say.
fn copies(dirs: &Dirs, id: &str) -> Vec<Copy> {
    let listing =
        says(dirs, &["list", "--app", "--columns=application,installation,origin,branch"]).unwrap_or_default(); // (not shown)
    listing
        .lines()
        .filter_map(|line| {
            let mut columns = line.split('\t').map(str::trim);
            let mut next = || columns.next().unwrap_or_default().to_string();
            (next() == id).then(|| Copy { scope: next(), origin: next(), branch: next() })
        })
        .collect()
}

/// Which copies of an app [`uninstall_flatpak`] takes off: for each the option that says
/// where it is, and its name. Where there is one, or none can be listed, Flatpak finds
/// it by the id; one of several is named with its branch, since the same person can have
/// two (Flathub's `stable` and a file's `master`), and by the id alone Flatpak takes off
/// neither.
fn copies_of(dirs: &Dirs, id: &str, from_file: bool, added: &[flatpaks::Added]) -> Vec<(Option<String>, String)> {
    let mut there = copies(dirs, id);
    let theirs = |copy: &Copy| added.iter().any(|store| store.remote == copy.origin);
    if there.iter().any(theirs) {
        there.retain(|copy| !theirs(copy));
        if there.is_empty() {
            return Vec::new();
        }
    }
    there.retain(|copy| !from_file || copy.scope == "user"); // (not shown)
    if there.len() < 2 {
        return vec![(from_file.then(|| "--user".to_string()), id.to_string())];
    }
    // Of a file's, the ones from no source of apps (Flatpak notes a source without an
    // address for those); of any other, those from Flathub or Fedora. One from a store
    // the person added is neither (see `uninstall_from_store`).
    let stores: Vec<String> = dirs
        .flatpak_roots
        .iter()
        .flat_map(|root| flatpaks::remotes(root))
        .filter(|remote| !remote.address.is_empty())
        .map(|remote| remote.name)
        .collect();
    let wanted = |copy: &Copy| match copy.origin.as_str() {
        "flathub" | "fedora" => !from_file, // (not shown)
        other => from_file && !stores.iter().any(|store| store == other),
    };
    let any = there.iter().any(wanted);
    there
        .iter()
        .filter(|copy| !any || wanted(copy))
        .map(|copy| {
            let place = match copy.scope.as_str() {
                "user" => Some("--user".to_string()),
                "" => None,
                "system" => Some("--system".to_string()),
                other => Some(format!("--installation={other}")), // (not shown)
            };
            (place, copy.named(id))
        })
        .collect()
}

/// Install a downloaded Flatpak file, for this person alone, and give the app it
/// became. What it is is read first (see `bundle`): only an app is installed, never
/// in the place of one that is there from elsewhere unless the person said so, and
/// Flatpak is given a clean copy.
pub(super) fn install_bundle(
    dirs: &Dirs,
    file: &Path,
    accepted: &[String],
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<String> {
    let bundle = bundle::read(file)?;
    let Some(id) = bundle.app().map(str::to_string) else {
        return Err(crate::said::not_an_app(&bundle.reference));
    };
    journal::note(format!("The file is {}", bundle.reference)); // (not shown)
    let there = in_the_way(dirs, &id, accepted.contains(&holds(&id)));
    if let Some(there) = there.as_deref().filter(|_| !accepted.contains(&may_replace(&id))) {
        return Err(crate::said::would_replace(&id, there));
    }
    // Its runtime comes from the person's own sources, as it is installed for them alone:
    // not while one of those is taken for Flathub and is not.
    if let Some(other) = remote_address(dirs, "--user", "flathub").filter(|at| !is_its_own_address("flathub", at)) {
        return Err(not_the_real("flathub", &other));
    }
    // A bundle can name where to get its runtime, and Flatpak would add that as a
    // lasting source. Only Flathub's own is passed on.
    let named = bundle.runtime_repo.as_deref();
    let flathub = named.filter(|repo| FLATHUB_REPO_FILES.contains(repo)).map(|_| FLATHUB_REPO);
    let clean = free_name(file.parent().unwrap_or(Path::new("")), &format!("{id}.flatpak"));
    let written = bundle::write_clean(&bundle, file, &clean, flathub);
    let said = written.and_then(|()| {
        // "--reinstall" so that installing again, or a newer version over an older
        // one, goes through.
        let path = clean.display().to_string();
        let args = ["install", "--user", "--noninteractive", "--reinstall", &path];
        super::stage::on(super::stage::Stage::Installing);
        run_program_said(&dirs.flatpak, &args, "Flatpak", &clean.with_extension("log"), progress)
    });
    // Whether or not it went through, the copy has done its work.
    let _ = std::fs::remove_file(&clean);
    let Err(error) = said else { return Ok(id) };
    let why = error.told("").detail;
    // The very one that is there, installed again: Flatpak (1.14) says so and stops,
    // "--reinstall" or not. It is there, which is what was asked for.
    let same = "already installed"; // (not shown)
    if there.is_none() && why.contains(same) {
        return Ok(id);
    }
    // One signed by its source, in the person's own Flatpaks.
    if let Some(there) = there.filter(|_| why.contains("GPG")) {
        return Err(crate::said::uninstall_first(&there));
    }
    match named.filter(|repo| flathub.is_none() && !repo.is_empty() && why.contains("requires the runtime")) {
        Some(repo) => Err(Error::Unsupported(format!(
            "This bundle would also add {repo} as a lasting place for Flatpak to install from, which Crumpet Market does not let a bundle do. Install it from its maker's Flatpak source instead, if you trust it."
        ))),
        None => Err(error),
    }
}

/// Where Flathub publishes the file that adds it as a source: a bundle may name these.
const FLATHUB_REPO_FILES: [&str; 2] = [FLATHUB_REPO, "https://flathub.org/repo/flathub.flatpakrepo"]; // (not shown)

/// Is this Flatpak app on the device, in any of Flatpak's installations?
pub fn flatpak_app_installed(dirs: &Dirs, id: &str) -> bool {
    flatpak_app_id_ok(id) && dirs.flatpak_roots.iter().any(|root| root.join("app").join(id).is_dir())
}
