//! A place server apps run at: this computer, another one at home, a server system. What
//! the store does with an app is the same at each.

#[cfg(feature = "remote")]
use super::remote::{Key, Known, Remote};
#[cfg(feature = "remote")]
use super::truenas::TrueNas;
use super::{account, Found, Installed, Machine, Mended, Podman, Ready, State, Step, Tell, Updated};
use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::http::Http;
use crumpet_fetch::servers::Server;
use crumpet_fetch::told::{Action, Told};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// The person's folders an app is given, by their keys in its entry.
pub type Folders = BTreeMap<String, String>;

/// (Each does what [`Podman`]'s of the same name says.)
pub trait Place: Send + Sync {
    fn ready(&self) -> Result<Ready>;
    fn list(&self) -> Result<Vec<Found>>;
    fn find(&self, id: &str) -> Result<Option<Found>>;
    fn install(&self, app: &Server, folders: &Folders, tell: Tell) -> Result<Installed>;
    fn update(&self, app: &Server, tell: Tell) -> Result<Updated>;
    fn go_back(&self, id: &str, to: &str, tell: Tell) -> Result<Installed>;
    fn mend(&self, id: &str, tell: Tell) -> Result<Mended>;
    fn share(&self, id: &str, shared: bool, tell: Tell) -> Result<Installed>;
    fn give_folders(&self, id: &str, folders: &Folders, tell: Tell) -> Result<Installed>;
    fn turn(&self, id: &str, on: bool, tell: Tell) -> Result<Installed>;
    fn remove(&self, id: &str, data_too: bool) -> Result<()>;
    fn kept(&self, id: &str) -> Result<bool>;

    /// The other devices at home can open every app here, as soon as it has its owner: there
    /// is nothing to switch on.
    fn always_shared(&self) -> bool {
        false
    }

    fn address(&self, installed: &Installed) -> Result<String>;
    fn address_at_home(&self, installed: &Installed) -> Option<String>;

    /// The folders in `at` there, by name, to choose one from; hidden ones left out. With
    /// nothing given, the person's own folder. Also where that is.
    fn folders_in(&self, at: &str) -> Result<(String, Vec<String>)>;
    /// The folder all others there are in.
    fn top(&self) -> &str {
        "/"
    }
    /// Whether an app may be given that folder.
    fn may_give(&self, at: &str) -> bool {
        at != self.top()
    }

    /// Install Podman, where [`Place::ready`] says it is lacking.
    fn get_podman(&self) -> Result<()>;

    /// See [`Machine::remember`] and [`Machine::let_go`].
    fn remember(&self, _password: &str) {}
    fn let_go(&self) -> Result<()> {
        Ok(())
    }

    /// Does the app have its owner ([`account::is_made`])?
    fn has_owner(&self, http: &dyn Http, installed: &Installed) -> Result<bool> {
        account::is_made(http, &installed.app, &self.address(installed)?)
    }

    fn make_owner(&self, http: &dyn Http, installed: &Installed, who: &Owner) -> Result<()> {
        account::make(http, installed, &self.address(installed)?, who)
    }
}

/// The first account of an app, as the person gave it. (Never written down: no `Debug`.)
pub struct Owner {
    pub name: String,
    pub password: String,
    /// Theirs, as `de-DE`.
    pub language: String,
    /// What each kind of folder is called in it, by its key: the app's libraries are called
    /// that. (Without one, in English.)
    pub folders: BTreeMap<String, String>,
}

/// A computer, with Podman on it.
pub struct Computer(pub Arc<dyn Machine>);

impl Computer {
    fn podman(&self) -> Result<Podman<'_>> {
        Podman::on(self.0.as_ref())
    }
}

impl Place for Computer {
    fn ready(&self) -> Result<Ready> {
        self.podman()?.ready()
    }
    fn list(&self) -> Result<Vec<Found>> {
        self.podman()?.list()
    }
    fn find(&self, id: &str) -> Result<Option<Found>> {
        self.podman()?.find(id)
    }
    fn install(&self, app: &Server, folders: &Folders, tell: Tell) -> Result<Installed> {
        self.podman()?.install(app, folders, tell)
    }
    fn update(&self, app: &Server, tell: Tell) -> Result<Updated> {
        self.podman()?.update(app, tell)
    }
    fn go_back(&self, id: &str, to: &str, tell: Tell) -> Result<Installed> {
        self.podman()?.go_back(id, to, tell)
    }
    fn mend(&self, id: &str, tell: Tell) -> Result<Mended> {
        self.podman()?.mend(id, tell)
    }
    fn share(&self, id: &str, shared: bool, tell: Tell) -> Result<Installed> {
        self.podman()?.share(id, shared, tell)
    }
    fn give_folders(&self, id: &str, folders: &Folders, tell: Tell) -> Result<Installed> {
        self.podman()?.give_folders(id, folders, tell)
    }
    fn turn(&self, id: &str, on: bool, tell: Tell) -> Result<Installed> {
        self.podman()?.turn(id, on, tell)
    }
    fn remove(&self, id: &str, data_too: bool) -> Result<()> {
        self.podman()?.remove(id, data_too)
    }
    fn kept(&self, id: &str) -> Result<bool> {
        self.podman()?.kept(id)
    }
    fn address(&self, installed: &Installed) -> Result<String> {
        self.podman()?.address(installed)
    }
    fn address_at_home(&self, installed: &Installed) -> Option<String> {
        self.podman().ok()?.address_at_home(installed)
    }
    fn folders_in(&self, at: &str) -> Result<(String, Vec<String>)> {
        let said = self.0.script(
            r#"cd "${1:-$HOME}" && pwd -P || exit 1
for one in */; do if [ -d "$one" ]; then echo "${one%/}"; fi; done"#, // (not shown)
            &[at],
        )?;
        let mut lines = said.lines().map(str::to_string);
        let here = lines.next().ok_or_else(|| Error::NotFound(at.into()))?;
        let mut names: Vec<String> = lines.collect();
        names.sort_by_key(|name| name.to_lowercase());
        Ok((here, names))
    }
    fn get_podman(&self) -> Result<()> {
        self.podman()?.get_podman()
    }
    fn remember(&self, password: &str) {
        self.0.remember(password);
    }
    fn let_go(&self) -> Result<()> {
        self.0.let_go()
    }
}

/// How the person's other computers at home are reached, or how a test has it.
#[cfg(feature = "remote")]
pub trait Reach: Send + Sync {
    /// Add one, with the person's password there (see [`Remote::add`] and [`TrueNas::add`]).
    fn add(&self, address: &str, user: &str, password: &str, key: Key) -> Result<(Known, Arc<dyn Place>)>;
    /// One that was added before.
    fn open(&self, known: &Known, key: Key) -> Arc<dyn Place>;
}

/// A TrueNAS over its own interface, any other over SSH.
#[cfg(feature = "remote")]
pub struct AtHome;

#[cfg(feature = "remote")]
impl Reach for AtHome {
    fn add(&self, address: &str, user: &str, password: &str, key: Key) -> Result<(Known, Arc<dyn Place>)> {
        if let Some((there, word)) = TrueNas::add(address, user, password)? {
            let known = Known { sealed: key.seal(&word)?, ..there.known().clone() };
            return Ok((known, Arc::new(there)));
        }
        let remote = Remote::add(address, user, password, key)?;
        Ok((remote.known().clone(), Arc::new(Computer(Arc::new(remote)))))
    }
    fn open(&self, known: &Known, key: Key) -> Arc<dyn Place> {
        if known.sealed.is_empty() {
            return Arc::new(Computer(Arc::new(Remote::new(known.clone(), key))));
        }
        // (Sealed with another key than this device has now: turned away there, and said so.)
        Arc::new(TrueNas::new(known.clone(), &key.unseal(&known.sealed).unwrap_or_default()))
    }
}

/// A made-up place, for a demonstration and for tests: nothing is downloaded and nothing
/// runs, and everything else goes as it does for real.
#[derive(Default)]
pub struct Pretend(Mutex<Made>);

#[derive(Default)]
struct Made {
    apps: BTreeMap<String, Found>,
    before: BTreeMap<String, Installed>,
    owners: BTreeSet<String>,
    kept: BTreeSet<String>,
    lacks_podman: bool,
    nas: bool,
    away: bool,
    wants_password: bool,
    let_go: usize,
}

impl Pretend {
    /// One that goes as a TrueNAS does: an app waits at another port for its owner, and every
    /// device at home can open it after that.
    pub fn nas() -> Pretend {
        Pretend(Mutex::new(Made { nas: true, ..Made::default() }))
    }

    /// One without Podman. It is there once it was asked for, as if it was installed then.
    pub fn bare() -> Pretend {
        Pretend(Mutex::new(Made { lacks_podman: true, ..Made::default() }))
    }

    /// The app stops by itself, as one does whose disk is full.
    pub fn fails(&self, id: &str) {
        if let Some(found) = self.made().apps.get_mut(id) {
            found.state = State::Failed;
        }
    }

    /// The power went in the middle of its update, and the new version does not come up.
    pub fn cut_off(&self, id: &str) {
        if let Some(found) = self.made().apps.get_mut(id) {
            found.unfinished = true;
        }
    }

    /// It does not answer any more, or does again.
    pub fn away(&self, away: bool) {
        self.made().away = away;
    }

    /// The next time sharing is changed, that is done but for the firewall, which its
    /// administrator's password is wanted for.
    pub fn wants_password(&self) {
        self.made().wants_password = true;
    }

    /// How often it was asked to forget the key of the device that asks.
    pub fn let_go_of(&self) -> usize {
        self.made().let_go
    }

    /// As if the app had been set up anew: whoever had an account in it has none.
    pub fn loses_owner(&self, id: &str) {
        self.made().owners.remove(id);
    }

    fn answers(&self) -> Result<()> {
        match self.made().away {
            true => Err(Told::new("That computer doesn't answer.").into()),
            false => Ok(()),
        }
    }

    fn made(&self) -> MutexGuard<'_, Made> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn change(&self, id: &str, change: impl FnOnce(&mut Found)) -> Result<Installed> {
        let mut made = self.made();
        let found = made.apps.get_mut(id).ok_or_else(|| Error::NotFound(id.into()))?;
        change(found);
        found.state = if found.installed.off { State::Off } else { State::Running };
        Ok(found.installed.clone())
    }

    fn download(app: &Server, tell: Tell) -> Result<()> {
        let size = app.download(std::env::consts::ARCH);
        for part in 0..=10 {
            if !tell(Step::Downloading(size / 10 * part, size)) {
                return Err(Error::Cancelled);
            }
        }
        Ok(())
    }
}

impl Place for Pretend {
    fn ready(&self) -> Result<Ready> {
        self.answers()?;
        let lacked = std::mem::take(&mut self.made().lacks_podman);
        Ok(if lacked { Ready::NeedsPodman } else { Ready::Yes })
    }
    fn list(&self) -> Result<Vec<Found>> {
        self.answers()?;
        Ok(self.made().apps.values().cloned().collect())
    }
    fn find(&self, id: &str) -> Result<Option<Found>> {
        self.answers()?;
        Ok(self.made().apps.get(id).cloned())
    }
    fn install(&self, app: &Server, folders: &Folders, tell: Tell) -> Result<Installed> {
        self.answers()?;
        Pretend::download(app, tell)?;
        tell(Step::Starting);
        let mut installed = Installed::of(app.clone(), app.port);
        installed.folders = folders.clone();
        let mut made = self.made();
        if made.nas {
            installed.port = 24_680;
        }
        let found = Found { installed: installed.clone(), state: State::Running, before: None, unfinished: false };
        if !made.kept.remove(&app.id) {
            made.owners.remove(&app.id);
        }
        made.apps.insert(app.id.clone(), found);
        Ok(installed)
    }
    fn update(&self, app: &Server, tell: Tell) -> Result<Updated> {
        self.answers()?;
        let old = self.find(&app.id)?.ok_or_else(|| Error::NotFound(app.id.clone()))?.installed;
        if old.app.same_images(app) {
            return Ok(Updated::Same);
        }
        Pretend::download(app, tell)?;
        tell(Step::Copying);
        tell(Step::Starting);
        self.change(&app.id, |found| {
            found.before = Some(old.app.version.clone());
            found.installed.app = app.clone();
        })?;
        self.made().before.insert(app.id.clone(), old);
        Ok(Updated::Yes)
    }
    fn go_back(&self, id: &str, to: &str, tell: Tell) -> Result<Installed> {
        self.answers()?;
        let old = self.made().before.remove(id).filter(|old| old.app.version == to);
        let old = old.ok_or_else(|| Error::NotFound(id.into()))?;
        tell(Step::GoingBack);
        self.change(id, |found| {
            found.installed.app = old.app;
            found.before = None;
        })
    }
    fn mend(&self, id: &str, tell: Tell) -> Result<Mended> {
        let before = self.made().apps.get_mut(id).filter(|found| found.unfinished).map(|found| {
            found.unfinished = false;
            found.before.clone().unwrap_or_default()
        });
        let why = "It stopped."; // (not shown)
        match before {
            Some(before) => self.go_back(id, &before, tell).map(|_| Mended::WentBack(why.into())),
            None => Ok(Mended::Nothing),
        }
    }
    fn share(&self, id: &str, shared: bool, _: Tell) -> Result<Installed> {
        self.answers()?;
        let changed = self.change(id, |found| found.installed.shared = shared)?;
        match std::mem::take(&mut self.made().wants_password) {
            true => {
                Err(Told::new("Your password on that computer is needed for this.").action(Action::Password).into())
            }
            false => Ok(changed),
        }
    }
    fn give_folders(&self, id: &str, folders: &Folders, _: Tell) -> Result<Installed> {
        self.answers()?;
        self.change(id, |found| found.installed.folders = folders.clone())
    }
    fn turn(&self, id: &str, on: bool, _: Tell) -> Result<Installed> {
        self.answers()?;
        self.change(id, |found| found.installed.off = !on)
    }
    fn remove(&self, id: &str, data_too: bool) -> Result<()> {
        self.answers()?;
        let mut made = self.made();
        made.apps.remove(id);
        made.before.remove(id);
        if data_too {
            made.kept.remove(id);
        } else {
            made.kept.insert(id.into());
        }
        Ok(())
    }
    fn kept(&self, id: &str) -> Result<bool> {
        self.answers()?;
        Ok(self.made().kept.contains(id))
    }
    fn always_shared(&self) -> bool {
        self.made().nas
    }
    fn address(&self, installed: &Installed) -> Result<String> {
        self.answers()?;
        Ok(format!("http://127.0.0.1:{}", installed.port)) // (not shown)
    }
    fn address_at_home(&self, installed: &Installed) -> Option<String> {
        installed.shared.then(|| format!("http://192.168.1.20:{}", installed.port))
        // (not shown)
    }
    fn folders_in(&self, at: &str) -> Result<(String, Vec<String>)> {
        self.answers()?;
        let names: &[&str] = match at {
            "" | "/home/sam" => &["Audiobooks", "Documents", "Music", "Videos"], // (not shown)
            "/home/sam/Videos" => &["Films", "Series"],                          // (not shown)
            "/home" => &["sam"],                                                 // (not shown)
            "/" => &["home", "media"],                                           // (not shown)
            _ => &[],
        };
        let here = if at.is_empty() { "/home/sam" } else { at }; // (not shown)
        Ok((here.into(), names.iter().map(|name| name.to_string()).collect()))
    }
    fn let_go(&self) -> Result<()> {
        self.answers()?;
        self.made().let_go += 1;
        Ok(())
    }
    fn get_podman(&self) -> Result<()> {
        self.made().lacks_podman = false;
        Ok(())
    }
    fn has_owner(&self, _: &dyn Http, installed: &Installed) -> Result<bool> {
        self.answers()?;
        Ok(!account::known(&installed.app) || self.made().owners.contains(&installed.app.id))
    }
    fn make_owner(&self, _: &dyn Http, installed: &Installed, who: &Owner) -> Result<()> {
        self.answers()?;
        if let Some(problem) = account::problem(&who.name, &who.password) {
            return Err(Error::Unsupported(problem.into()));
        }
        self.made().owners.insert(installed.app.id.clone());
        if self.always_shared() {
            self.change(&installed.app.id, |found| {
                (found.installed.port, found.installed.shared) = (found.installed.app.port, true);
            })?;
        }
        Ok(())
    }
}
