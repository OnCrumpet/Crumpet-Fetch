//! What an install that went through comes to: whether it is the store's to keep in
//! its library, the entry it keeps, what is to be done on disk (a menu entry, the
//! version it replaces taken away), what the person is told, and whether an update is
//! still to come. Worked out here, from what is known, so that every case can be
//! tested; the interface only carries it out and shows it.

use super::{Action, Outcome};
use crumpet_fetch::catalog::UpdateStatus;
use crumpet_fetch::library::InstalledApp;
use crumpet_fetch::model::AppSummary;
use std::path::PathBuf;

/// Whose the installed thing is now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keeper {
    /// Nothing was installed here: a command for the person to run, another store
    /// taking over, a torrent client fetching it.
    Nobody,
    /// The system's package manager (a package, a build from the AUR) keeps track of it.
    System,
    /// The store placed it, and keeps it in its own library.
    Library,
}

/// Who keeps what an install of this kind puts on the device.
pub fn keeper(action: &Action) -> Keeper {
    match action {
        // (A whole system is fetched like an app, and put in after that: see `new_system`.)
        Action::ShowCommand
        | Action::SetUpGooglePlay
        | Action::OpenStore
        | Action::OpenLauncher
        | Action::Torrent
        | Action::NewSystem => Keeper::Nobody,
        Action::RunCommand | Action::BuildFromAur | Action::Click => Keeper::System,
        Action::UpdateMacApp | Action::UpgradeMacApp => Keeper::System,
        _ => Keeper::Library,
    }
}

/// The same, knowing where it came from: what winget installed (a command run, as
/// a system package is) is kept in the library, which is how it is known to be
/// there afterwards. Asked of the system instead, it was not: winget's list did not
/// name it, and the installed app was forgotten, its page offering Install again
/// (Windows Server, the same session; Windows 11, after a restart). Its removal
/// from the library has winget uninstall it. Scoop's and Homebrew's likewise: neither is
/// the system's, and no list of the system's names what they installed.
pub fn keeper_of(action: &Action, source: crumpet_fetch::model::SourceKind) -> Keeper {
    use crumpet_fetch::model::SourceKind as S;
    match (keeper(action), source) {
        (Keeper::System, S::Winget | S::Scoop | S::Homebrew) => Keeper::Library,
        (keeper, _) => keeper,
    }
}

/// The same, once it went through. An app from Google Play is the library's as soon as it has
/// come; until then the person may still be looking at its page there.
pub fn keeper_after(action: &Action, source: crumpet_fetch::model::SourceKind, outcome: &Outcome) -> Keeper {
    match action {
        Action::GooglePlay | Action::SetUpGooglePlay if outcome.file.is_some() => Keeper::Library,
        Action::GooglePlay | Action::SetUpGooglePlay => Keeper::Nobody,
        _ => keeper_of(action, source),
    }
}

/// Something to do on disk, which needs what only the interface has (the store's own
/// icon) or is best done where the result is shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// A newer copy of Crumpet Market itself: its menu entry is pointed at this file.
    BecomeStore(PathBuf),
    /// Started from the app menu like anything else installed: an entry for it.
    MenuEntry { id: String, name: String, file: PathBuf },
    /// The version this replaces was another file: it goes (see
    /// `install::remove_replaced`, which leaves one that another app is started by).
    RemoveOld(PathBuf),
}

/// What is known when an install has gone through.
pub struct Done<'a> {
    pub summary: &'a AppSummary,
    /// Its name as the person saw it (its page's), which the library keeps.
    pub name: &'a str,
    pub version: &'a str,
    /// The option chosen, as the page put it ("AppImage · x86_64").
    pub label: &'a str,
    /// The file's name as published.
    pub file_name: &'a str,
    pub outcome: &'a Outcome,
    /// The library's entry for it before this install, if it had one.
    pub before: Option<&'a InstalledApp>,
    /// This is Crumpet Market itself.
    pub is_bilby: bool,
    /// The app was found on the computer, and its new version went where the person
    /// keeps it (see `found`): that place.
    pub kept_at: Option<PathBuf>,
    /// Who published it and what its build did, as of this install.
    pub seen: Option<crumpet_fetch::guard::Seen>,
    /// The version the store would offer, and how ("AppImage"): an older one installed
    /// on purpose leaves that update to come.
    pub offered: Option<(&'a str, String)>,
    pub now: u64,
}

/// The library's entry, what to do on disk, what to say, and its update status.
#[derive(Debug, Clone)]
pub struct Finished {
    pub entry: InstalledApp,
    pub steps: Vec<Step>,
    /// What the page says, in place of the install's own message; `None` keeps it.
    pub message: Option<String>,
    pub update: UpdateStatus,
}

/// Work out what an install that went through comes to (for one the library keeps:
/// see `keeper`).
pub fn finish(done: Done) -> Finished {
    let mut entry = InstalledApp::new(done.summary, done.version, done.label, done.file_name, done.now);
    entry.name = done.name.to_string();
    entry.path = done.outcome.file.as_ref().map(|path| path.display().to_string());
    entry.store_managed = done.outcome.store_managed;
    entry.flatpak = done.outcome.flatpak_app.clone().unwrap_or_default();
    entry.package = done.outcome.package.clone().unwrap_or_default();
    entry.source = done.outcome.source.clone().unwrap_or_default();
    let mut steps = Vec::new();
    let mut message = None;
    // The file of the version before, where the store placed it and this one is another.
    // Never a Windows program: beside what starts it is its whole Windows, with what
    // the person saved in it. That goes only when they remove the app. Nor what was
    // unpacked from an archive, for the same reason.
    let old = |file: &PathBuf| {
        done.before
            .filter(|before| before.store_managed)
            .and_then(|before| before.path.as_ref())
            .map(PathBuf::from)
            .filter(|old| old != file && !crate::winrun::is_launcher(old) && !crate::teacake::is_launcher(old))
            .filter(|old| !super::unpacked::is_launcher(old))
    };
    match (&done.kept_at, done.outcome.file.as_ref()) {
        // A newer copy of the store itself: its own menu entry, not a second one.
        (_, Some(file)) if done.is_bilby && done.outcome.store_managed => {
            // What the file is, kept: the older copy looks before it hands over.
            entry.remember_file(file);
            steps.push(Step::BecomeStore(file.clone()));
            steps.extend(old(file).map(Step::RemoveOld));
            message = Some(format!(
                "Crumpet Market {} is on this device. Press Open to restart into it; it also starts next time you open Crumpet Market from your app menu.",
                done.version
            ));
        }
        // An app found on the computer: its new version went where the person keeps it.
        (Some(kept), _) => {
            entry.path = Some(kept.display().to_string());
            entry.found_at = kept.display().to_string();
            entry.store_managed = false;
            message = Some(format!("Updated where you keep it: {}", kept.display()));
        }
        // (A font is nothing to start: no menu entry.)
        (None, Some(file)) if done.outcome.store_managed && !super::fonts::is_font(file) => {
            // (Teacake puts an Android app in the menu itself, with the app's own icon.)
            // (An AI model is opened in the app that runs it, which has its own entry.)
            if !crate::teacake::is_launcher(file) && !crate::ai_models::is_model(file) {
                steps.push(Step::MenuEntry { id: entry.id.clone(), name: entry.name.clone(), file: file.clone() });
            }
            // (The install's message ends in where the file is, with no full stop.)
            if !crate::ai_models::is_model(file) {
                message = Some(format!("{}. It is in your app menu.", done.outcome.message.trim_end_matches('.')));
            }
            steps.extend(old(file).map(Step::RemoveOld));
        }
        // An AI model the person got in Jan themselves takes the place of the one put there
        // from here.
        (None, Some(file)) if crate::ai_models::is_model(file) => steps.extend(old(file).map(Step::RemoveOld)),
        _ => {}
    }
    // Where nothing could be found out this time, the last word stands: a change of
    // hands must still be noticed at the next install.
    entry.seen = done.seen.or_else(|| done.before.and_then(|before| before.seen.clone()));
    // Installing an older version on purpose leaves an update to come: against the
    // version the store would offer, not the newest listed (which may be a nightly).
    let update = match done.offered {
        Some((newest, label))
            if !newest.is_empty()
                && crumpet_fetch::version::offers_newer(done.summary.id.source, newest, done.version) =>
        {
            UpdateStatus::Available { version: newest.to_string(), label }
        }
        _ => UpdateStatus::UpToDate,
    };
    Finished { entry, steps, message, update }
}

#[cfg(test)]
mod tests;
