//! An install, carried out: everything between the file that was chosen and the library's
//! entry for the app, which every app that installs would otherwise do again around
//! [`install::execute_for`].
//!
//! 1. Before it: [`line_up`] says what has to be installed first ([`crate::first`]), and
//!    which licences are to be read ([`crumpet_fetch::agreements`]). Both are asked of the
//!    person by the client, as here nobody is asked anything.
//! 2. [`carry_out`], away from the window: the sign-in of the store a game was bought at is
//!    lent, and taken back however it ends; an AppImage is made to run where FUSE is
//!    missing; and [`News`] tells how far it has got.
//! 3. [`put_away`], once it went through: the entry in the app menu, the version before it
//!    taken off the disk, and the app put in the library every Crumpet app shares.

use crate::first;
use crate::install::finish::{self, Done, Finished, Keeper, Step};
use crate::install::stage::{self, Stage};
use crate::install::{self, journal, Action, Dirs, Outcome};
use crate::needs;
use crumpet_fetch::agreements::{Accepted, Agreement};
use crumpet_fetch::catalog::Catalog;
use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::http::Http;
use crumpet_fetch::library::{InstalledApp, Library};
use crumpet_fetch::model::{AppDetails, AppId, AppSummary, InstallOption, SourceKind};
use crumpet_fetch::platform::Platform;
use crumpet_fetch::told::{self, First, Helper, Told};
use crumpet_fetch::turn::Turn;
use crumpet_fetch_accounts::gog_keys::Working;
use crumpet_fetch_accounts::{epic_account, gog_account, store_account};
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

/// What is to be installed, as it was chosen on its page.
#[derive(Debug, Clone)]
pub struct Wanted {
    pub app: AppSummary,
    pub option: InstallOption,
    pub version: String,
    /// Its name as the person saw it, which the library keeps.
    pub name: String,
    /// The version the store would offer, and how ("AppImage"): an older one chosen on
    /// purpose leaves that update to come.
    pub offered: Option<(String, String)>,
    /// What the person has said yes to for this one alone, a copy that is replaced say (see
    /// [`install::execute_accepting`]). The licences they accepted are [`Carrier::accepted`].
    pub accepted: Vec<String>,
    /// For a build from the AUR: the installed packages the person was told it takes the
    /// place of ([`install::aur::carry_out`], which takes no other away).
    pub replacing: Vec<String>,
    pub without_fuse: WithoutFuse,
    /// Who published it and what its build did, where that was looked up.
    pub seen: Option<crumpet_fetch::guard::Seen>,
}

impl Wanted {
    /// The choice `option` of the release `details` offers, by the name its page has.
    pub fn of(details: &AppDetails, option: &InstallOption, version: &str, name: &str) -> Wanted {
        let offered = details.release.as_ref().map(|release| {
            (release.version.clone(), release.options.first().map(InstallOption::label).unwrap_or_default())
        });
        Wanted {
            app: details.summary.clone(),
            option: option.clone(),
            version: version.to_string(),
            name: name.to_string(),
            offered,
            accepted: Vec::new(),
            replacing: Vec::new(),
            without_fuse: WithoutFuse::Fine,
            seen: None,
        }
    }

    pub fn id(&self) -> String {
        self.app.id.to_string()
    }
}

/// All that goes in for one app, in the order it is to be installed: what it cannot do
/// without, before that whatever *that* needs, and last the app.
#[derive(Debug, Clone)]
pub struct LinedUp {
    pub all: Vec<Wanted>,
    /// The licences all of this accepts that the person has not accepted yet: to be read
    /// before the first of them, and once accepted written into [`Library::accepted`]
    /// ([`crumpet_fetch::agreements::accept`]), from where each install has them.
    pub owed: Vec<Agreement>,
}

/// Work that out for `wanted`, whose own licences are `owed` ([`first::licences`]).
/// `missing` is what one of them needs that is not here ([`first::missing`]), and `look_up`
/// finds it ([`first::look_up`]). The error says what could not be found. For a client that
/// puts them in one after another; one that shows each on a page of its own keeps a
/// [`first::Line`].
pub fn line_up(
    wanted: Wanted,
    owed: Vec<Agreement>,
    missing: &dyn Fn(&Wanted) -> Option<First>,
    look_up: &dyn Fn(&First) -> std::result::Result<first::Found, Box<Told>>,
) -> std::result::Result<LinedUp, Box<Told>> {
    let mut lined = LinedUp { all: vec![wanted], owed };
    let mut had: Vec<String> = Vec::new();
    // (Each thing once: where it is still missing after it went in, the app's own error is
    // what the person reads. With nothing to install for it, likewise.)
    while let Some(first) = missing(&lined.all[0]).filter(|first| !first.any.is_empty() && !had.contains(&first.name)) {
        let found = look_up(&first)?;
        had.push(first.name);
        for agreement in found.owed {
            if !lined.owed.iter().any(|known| known.key == agreement.key) {
                lined.owed.push(agreement);
            }
        }
        lined.all.insert(0, Wanted::of(&found.details, &found.option, &found.version, &found.name));
    }
    Ok(lined)
}

/// What of these still has to go in, asked as their turn comes: another that was ahead in the
/// line may have needed the same first, such as Flatpak, and it asks for a password each time.
/// `missing` is as for [`line_up`], with this device as it is by now.
pub fn still_needed(mut all: Vec<Wanted>, missing: &dyn Fn(&Wanted) -> Option<First>) -> Vec<Wanted> {
    let ready = all.iter().rposition(|one| missing(one).is_none()).unwrap_or(0);
    all.split_off(ready)
}

/// [`first::look_up`] for a client that lines up all of it before the first goes in: what
/// comes through Flatpak is found where there is no Flatpak yet, too, and a Windows program
/// where Python is missing; [`line_up`] puts that in before it, by [`first::missing`].
pub fn look_up(
    first: &First,
    catalog: &Catalog,
    accepted: &[Accepted],
    pieces: &dyn Fn(&AppId, &str, &str) -> Vec<String>,
) -> std::result::Result<first::Found, Box<Told>> {
    let found = first::look_up(first, catalog, accepted, pieces);
    let off = catalog.disabled.contains(&SourceKind::Flathub);
    let then = found.as_ref().err().and_then(|told| once_in(&told.action, &catalog.platform, off));
    let Some(platform) = then else { return found };
    let mut then = Catalog::new(platform, catalog.http(), Default::default());
    then.disabled = catalog.disabled.clone();
    then.set_parental(catalog.parental);
    look_up(first, &then, accepted, pieces)
}

/// This device as it is once what `action` installs is in, where that makes a difference to
/// what can be found. (Not Flatpak where the person turned Flathub off.)
fn once_in(action: &told::Action, platform: &Platform, flathub_off: bool) -> Option<Platform> {
    let mut then = platform.clone();
    let linux = then.linux.as_mut()?;
    let has = match action {
        told::Action::Install(Helper::Flatpak) if !flathub_off => &mut linux.flatpak,
        told::Action::Install(Helper::Python) => &mut linux.windows,
        _ => return None,
    };
    // (Asked for with it here: it is not that, then.)
    (!std::mem::replace(has, true)).then_some(then)
}

/// What is done about FUSE, which most AppImages need to start.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum WithoutFuse {
    /// Nothing: it is here, or this is no AppImage.
    #[default]
    Fine,
    /// This package brings it, from the system's own repositories.
    Install(AppId),
    /// The system is read-only: this program adds it to the image, for the next restart.
    Layer(PathBuf),
    /// It is not to be had. The app is unpacked, and runs without.
    Unpack,
}

/// How far an install has got.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum News {
    /// A line for the log, which a person reads when something went wrong.
    Line(String),
    /// Of the app's own download, in percent. Told once for each.
    Percent(u8),
    /// What it is on once its own download is over, where that has a name.
    Stage(Stage),
}

/// What a client lends an install: its hold on the device, the shops and the accounts.
/// Asked each time it matters, as the person may sign out or press Cancel meanwhile.
pub trait Carrier {
    fn http(&self) -> Arc<dyn Http>;
    fn host(&self) -> &dyn crate::os::Host;
    /// With the downloads folder that is to be used for this one.
    fn dirs(&self) -> Dirs;
    /// Open a file or an address as the person's system does.
    fn open(&self, what: &Path) -> Result<()>;
    /// The library's entry for an app, where it has one.
    fn installed(&self, id: &str) -> Option<InstalledApp>;
    /// An app's page, for a package that is installed on the way.
    fn details(&self, id: &AppId) -> Result<AppDetails>;
    /// A working key for the GOG account that is good for most of an hour; an error
    /// ([`crate::said::sign_in_to_gog`]) where nobody is signed in.
    fn gog_key(&self) -> Result<Working>;
    /// Where the Epic account's sign-in is kept; an error likewise.
    fn epic_account(&self) -> Result<Arc<dyn epic_account::Kept>>;
    /// The sign-in at a store the person added themselves, for a file bought there.
    fn store_key(&self, address: &str) -> Result<store_account::Loan>;
    /// The keys of the licences the person has accepted ([`Library::accepted`]). The pieces of
    /// a run recipe whose licence is not among them do not go in. Asking about the others
    /// before the install begins is the client's to do ([`first::licences`], [`line_up`]).
    fn accepted(&self) -> Vec<String>;
    /// False once the person has pressed Cancel or Pause.
    fn going(&self) -> bool;
    /// Add FUSE to a read-only system's image with this program ([`needs::layering_here`]),
    /// for the next restart. True once that is done. A client that has done it already says
    /// so here.
    fn layer_fuse(&self, tool: &Path) -> bool {
        needs::layer_fuse(tool).is_ok()
    }
    /// An install this client does in a way of its own (a torrent client it has inside,
    /// say), in place of the usual one, or the error that nothing is to be installed for.
    /// None: the usual one, which begins once this has returned.
    fn instead(&self, _wanted: &Wanted, _progress: &mut Progress) -> Option<Result<Outcome>> {
        None
    }
}

/// How much has come in, and of how much; the answer says whether to go on.
pub type Progress<'a> = dyn FnMut(u64, Option<u64>) -> bool + 'a;

/// How an install went.
#[derive(Debug)]
pub struct Carried {
    pub result: Result<Outcome>,
    /// What it did, line by line.
    pub lines: Vec<String>,
    /// FUSE was added to the system's image: the app starts after the next restart.
    pub restart: bool,
    /// Until this is dropped no other Crumpet app installs this one: held until it is
    /// [`put_away`], or the other would put a second copy beside it that is in no library.
    pub turn: Option<Turn>,
}

/// Install `wanted`. Takes as long as the download does, so not on the window's thread;
/// `tell` is called on this one.
pub fn carry_out(wanted: &Wanted, with: &dyn Carrier, tell: Rc<dyn Fn(News)>) -> Carried {
    let mut restart = false;
    // (Another Crumpet app may be at the same one, and both would unpack into one folder.)
    let turn = Turn::now(&place_in_line(&with.dirs(), &wanted.id()));
    if turn.is_none() {
        return Carried { result: Err(crate::said::already_installing()), lines: Vec::new(), restart, turn };
    }
    let line = tell.clone();
    let (result, lines) = journal::keep_telling(
        move |said| line(News::Line(said.to_string())),
        || steps(wanted, with, &tell, &mut restart),
    );
    Carried { result, lines, restart, turn }
}

fn steps(wanted: &Wanted, with: &dyn Carrier, tell: &Rc<dyn Fn(News)>, restart: &mut bool) -> Result<Outcome> {
    // (Where the package does not come, whatever the reason, the app is unpacked: the
    // person is not sent to do anything.)
    let mut unpack = match &wanted.without_fuse {
        WithoutFuse::Install(package) => install_package(package, with).is_err(),
        WithoutFuse::Unpack => true,
        WithoutFuse::Fine | WithoutFuse::Layer(_) => false,
    };
    let staged = Rc::new(Cell::new(false));
    let mut told = None;
    let mut progress = |done: u64, total: Option<u64>| {
        // (Once it is on a step with a name, how much has come in is of something else.)
        if let Some(total) = total.filter(|total| *total > 0 && !staged.get()) {
            let percent = (done.min(total) as u128 * 100 / total as u128) as u8;
            if told != Some(percent) {
                told = Some(percent);
                tell(News::Percent(percent));
            }
        }
        with.going()
    };
    // Held until the install is over, and given back however it ends.
    let key = lend(wanted, with)?;
    let mut outcome = match with.instead(wanted, &mut progress) {
        Some(done) => done?,
        None => {
            let (tell, staged) = (tell.clone(), staged.clone());
            let on = move |stage: Stage| {
                staged.set(true);
                tell(News::Stage(stage));
            };
            stage::telling(on, || execute(wanted, with, &mut progress))?
        }
    };
    drop(key);
    if let (WithoutFuse::Layer(tool), Some(file)) = (&wanted.without_fuse, &outcome.file) {
        // (Only now is it known whether this one needs it.)
        if needs::wants_fuse_library(file) != Some(false) {
            *restart = with.layer_fuse(tool);
            unpack = !*restart;
        }
    }
    if let (true, Some(file)) = (unpack, outcome.file.clone()) {
        match install::unpack_appimage(&file) {
            Ok(program) => {
                outcome.file = Some(program);
                outcome.message = format!("{} Unpacked, so it runs here without FUSE.", outcome.message);
            }
            // Left as the file it is: opening it says what is wrong.
            Err(why) => outcome.message = format!("{} {why}", outcome.message),
        }
    }
    Ok(outcome)
}

/// What is locked while this app is being installed or taken off, in the settings every Crumpet app shares.
pub(crate) fn place_in_line(dirs: &Dirs, id: &str) -> PathBuf {
    let folder = dirs.config.join("installing"); // (not shown)
    let _ = std::fs::create_dir_all(&folder);
    folder.join(crumpet_fetch::plan::safe_file_name(&id.to_ascii_lowercase()))
}

fn execute(wanted: &Wanted, with: &dyn Carrier, progress: &mut Progress) -> Result<Outcome> {
    let (http, dirs, id) = (with.http(), with.dirs(), wanted.id());
    if wanted.option.plan.action == Action::BuildFromAur {
        let name = wanted.option.asset.name.split_whitespace().next().unwrap_or_default();
        return install::aur::carry_out(with.host(), http.as_ref(), &dirs, name, &wanted.replacing, progress);
    }
    let here = with.installed(&id);
    let accepted = [&wanted.accepted[..], &with.accepted()].concat();
    install::execute_for(
        Some(install::ForApp { id: &id, here: here.as_ref() }),
        with.host(),
        &wanted.option.plan,
        &wanted.option.asset,
        http.as_ref(),
        &dirs,
        &|what| with.open(what),
        &accepted,
        progress,
    )
}

/// A package the app needs, from the system's own repositories and with the system's own
/// question for the password.
pub fn install_package(package: &AppId, with: &dyn Carrier) -> Result<()> {
    let details = with.details(package)?;
    let nothing =
        || Error::Unsupported(format!("{} could not be installed: nothing to install was found.", package.key));
    let release = details.release.as_ref().filter(|release| !release.options.is_empty()).ok_or_else(nothing)?;
    let wanted = Wanted::of(&details, &release.options[0], &release.version, &details.summary.name);
    execute(&wanted, with, &mut |_, _| with.going()).map(|_| ())
}

/// A sign-in that is lent to an install, for as long as this is held.
struct Lent {
    gog: bool,
    epic: bool,
    _store: store_account::Loan,
}

impl Drop for Lent {
    fn drop(&mut self) {
        if self.gog {
            gog_account::take_back();
        }
        if self.epic {
            epic_account::take_back();
        }
    }
}

fn lend(wanted: &Wanted, with: &dyn Carrier) -> Result<Lent> {
    let action = &wanted.option.plan.action;
    let mut lent = Lent { gog: false, epic: false, _store: with.store_key(&wanted.option.asset.url)? };
    if *action == Action::GogGame {
        let working = with.gog_key()?;
        // (The install goes ahead with the key in hand, and the person is told, not left to
        // find out at the next.)
        if let Some(why) = &working.not_kept {
            journal::note(format!(
                "Your GOG sign-in could not be kept ({why}). This install goes on; sign in to GOG again in Settings before the next."
            ));
        }
        gog_account::lend(&working.access);
        lent.gog = true;
    }
    if *action == Action::EpicGame {
        epic_account::lend(with.epic_account()?);
        lent.epic = true;
    }
    Ok(lent)
}

/// Whose the installed app is now, and what the library was told.
#[derive(Debug)]
pub enum Put {
    /// Handed on (to Steam, to a torrent client): nothing is installed here by this app.
    HandedOn,
    /// The system's package manager keeps track of it.
    WithTheSystem,
    /// In the library.
    InTheLibrary(Box<PutAway>),
}

#[derive(Debug)]
pub struct PutAway {
    pub entry: InstalledApp,
    /// The entry it had before, where this was an update.
    pub before: Option<InstalledApp>,
    pub update: crumpet_fetch::catalog::UpdateStatus,
    /// What to say of it.
    pub message: String,
    /// The person keeps a copy of their own somewhere, which could not be replaced: that
    /// one is as it was, and the new one is beside it.
    pub own_copy_stays: bool,
}

/// Changes the shared library and writes it down.
pub type Save<'a> = &'a dyn Fn(&mut dyn FnMut(&mut Library)) -> Result<()>;

/// What is left to do once `wanted` has gone through. `library` is as it is now, and `save`
/// changes it. (Not for a client's own update, which it has to survive: that is
/// [`finish::finish`] with `is_bilby`, and the client's own steps.)
pub fn put_away(
    wanted: &Wanted,
    outcome: &Outcome,
    dirs: &Dirs,
    library: &Library,
    now: u64,
    save: Save,
) -> Result<Put> {
    match finish::keeper_of(&wanted.option.plan.action, wanted.app.id.source) {
        Keeper::Nobody => return Ok(Put::HandedOn),
        Keeper::System => return Ok(Put::WithTheSystem),
        Keeper::Library => {}
    }
    let id = wanted.id();
    let before = library.installed(&id).cloned();
    let found = before.as_ref().filter(|before| !before.found_at.is_empty());
    let kept_at = found.and_then(|before| written_over(Path::new(&before.found_at), outcome));
    let own_copy_stays = found.is_some() && kept_at.is_none() && outcome.store_managed;
    let Finished { mut entry, steps, message, update } = finish::finish(Done {
        summary: &wanted.app,
        name: &wanted.name,
        version: &wanted.version,
        label: &wanted.option.label(),
        file_name: &wanted.option.asset.name,
        outcome,
        before: before.as_ref(),
        is_bilby: false,
        kept_at,
        seen: wanted.seen.clone(),
        offered: wanted.offered.as_ref().map(|(version, label)| (version.as_str(), label.clone())),
        now,
    });
    // Extra content for a GOG game went into that game, and leaves with it.
    entry.inside = install::gog::put_into(&wanted.option.asset.url, outcome).unwrap_or_default();
    let mut message = message.unwrap_or_else(|| outcome.message.clone());
    // In the library first: what is on the disk is then never without an entry, and the
    // version before it stays until the new one is written down. (A copy of the person's own
    // has the new one in its place by now.)
    save(&mut |library| library.record_install(entry.clone()))?;
    for step in steps {
        match step {
            // (Said to be in the menu only once it is.)
            Step::MenuEntry { id, name, file } => {
                if install::add_menu_entry(dirs, &id, &name, &file).is_err() {
                    message = outcome.message.clone();
                }
            }
            Step::RemoveOld(old) => {
                let left = entry.left_behind.len();
                install::replace_old(dirs, library, &mut entry, &old);
                // (What would not go is kept, to be tried again. That it could not be written
                // down is no reason to say that the install failed.)
                if entry.left_behind.len() != left {
                    let _ = save(&mut |library| library.record_install(entry.clone()));
                }
            }
            Step::BecomeStore(_) => {}
        }
    }
    Ok(Put::InTheLibrary(Box::new(PutAway { entry, before, update, message, own_copy_stays })))
}

/// An app found on the computer gets its new version where the person keeps it: the file is
/// moved there. None where it cannot be, or this is no such file.
pub fn written_over(kept: &Path, outcome: &Outcome) -> Option<PathBuf> {
    let new = outcome.file.as_ref().filter(|_| outcome.store_managed)?;
    if needs::as_appimage(new).is_none() || !new.is_file() || new == kept {
        return None;
    }
    // To another disk it is copied, beside the old one first: a disk that fills up part way
    // must not leave the person with half a file where theirs was.
    if std::fs::rename(new, kept).is_err() {
        let mut beside = kept.file_name()?.to_os_string();
        beside.push(".crumpet-new"); // (not shown)
        let beside = kept.with_file_name(beside);
        if std::fs::copy(new, &beside).and_then(|_| std::fs::rename(&beside, kept)).is_err() {
            let _ = std::fs::remove_file(&beside);
            return None;
        }
        let _ = std::fs::remove_file(new);
    }
    Some(kept.to_path_buf())
}

#[cfg(test)]
pub(crate) mod tests;
