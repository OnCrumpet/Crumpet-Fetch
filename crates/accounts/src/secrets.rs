//! Where sign-ins are kept: the system's keyring where there is one, a private file
//! where there is not.
//!
//! A token stands in for the person at a store or a service, so it is worth more than
//! anything else Crumpet Market remembers. The system's keyring (the Secret Service on Linux,
//! which GNOME Keyring, KWallet and KeePassXC provide; the Keychain on a Mac; the
//! Credential Manager on Windows) keeps it encrypted, opens with the person's login,
//! and is left out of what a backup or a synced folder copies. Where no keyring
//! answers, the sign-in is kept in a file only the person can read, and Crumpet Market says so
//! and offers a keyring to install: silently falling back would be a promise broken.
//!
//! Everything goes through [`Vault`], so tests and the demo never touch a real
//! keyring, as everything on the network goes through `Http`.
//!
//! Each install of Crumpet Market has an id of its own for its entries (kept with the sign-ins, in the shared library):
//! a second copy run in another home folder, to try something, neither reads nor
//! removes the sign-ins of the first.
//!
//! [Run for real on Arch with KWallet's Secret Service (ksecretd 6.32): a secret was
//! set, read back and removed, and a session without a keyring was told apart at once.
//! Not tried with GNOME Keyring or KeePassXC, nor on Windows or a Mac.]

use crumpet_fetch::account::SignIns;
use crumpet_fetch::error::Result;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The name this device's key to the person's other computers at home is kept under
/// (`crumpet_fetch_install::servers::remote::Key`).
pub const HOME_KEY: &str = "home-key"; // (not shown)

/// The name and password of the Sunshine on this computer
/// (`crumpet_fetch_install::servers::sunshine::Owner`).
pub const SUNSHINE_KEY: &str = "sunshine"; // (not shown)

/// Where a vault keeps what it is given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// The system's own keyring.
    Keyring,
    /// A file only the person can read, because no keyring answered.
    File,
}

/// Somewhere to keep sign-ins, each under a short name of Crumpet's own.
pub trait Vault: Send + Sync {
    fn place(&self) -> Place;
    /// What is kept under `name`: `None` when nothing is, an error when it could not
    /// be asked (a locked keyring, say), which is not the same thing.
    fn get(&self, name: &str) -> Result<Option<String>>;
    fn set(&self, name: &str, value: &str) -> Result<()>;
    /// Nothing kept under `name` is not an error.
    fn forget(&self, name: &str) -> Result<()>;
    /// The names still in the private file from when no keyring answered, which a
    /// keyring has not taken over yet (see [`Together`]). None for any other vault.
    fn waiting(&self) -> Vec<String> {
        Vec::new()
    }
    /// Take over what is waiting.
    fn take_over(&self) -> Result<()> {
        Ok(())
    }
    /// The private file beside a keyring, for what the keyring does not take now.
    fn aside(&self) -> Option<&FileVault> {
        None
    }
}

/// Where in the settings a sign-in is.
type Field = fn(&mut SignIns) -> &mut String;

/// The sign-ins the settings hold, each with the name it is kept under and what it is
/// called in the keyring's own list, where the person may look.
const KEPT: [(&str, &str, Field); 5] = [
    // The same words in every language: the keyring finds an entry by them.
    ("github-token", "GitHub sign-in", |s| &mut s.github_token), // (not shown)
    ("qbittorrent-password", "qBittorrent password", |s| &mut s.qbittorrent_password), // (not shown)
    ("indexers-key", "Prowlarr or Jackett key", |s| &mut s.indexers_key), // (not shown)
    ("steamgriddb-key", "SteamGridDB key", |s| &mut s.steamgriddb_key), // (not shown)
    ("itad-key", "IsThereAnyDeal key", |s| &mut s.itad_key),     // (not shown)
];

/// Sign-ins that have no place in the settings, each a store's key to the person's
/// account there: the name it is kept under and what the keyring's list calls it.
pub const GOG: &str = "gog"; // (not shown)
/// The person's Epic session, as Legendary has it (see `epic_account`).
pub const EPIC: &str = "epic"; // (not shown)
/// A sign-in to Amazon Games from an earlier version, until it is forgotten (see
/// `amazon_account`).
pub const AMAZON: &str = "amazon"; // (not shown)
/// The person's own Steam Web API key, which reads what the account owns and how
/// long each game was played (it cannot buy or sell, nor change the account's
/// settings; it can also see and decline the account's trade offers).
pub const STEAM_KEY: &str = "steam-web-api-key"; // (not shown)
/// The person's own SteamGridDB key, which only reads pictures people uploaded: what
/// `crumpet_fetch::meta::steamgriddb` asks with. Without one it is not asked.
pub const STEAMGRIDDB_KEY: &str = "steamgriddb-api-key"; // (not shown)
/// The person's own IsThereAnyDeal key, which only reads prices: what
/// `crumpet_fetch::meta::prices` asks with. Without one, no prices are asked for.
pub const ITAD_KEY: &str = "isthereanydeal-api-key"; // (not shown)
/// The sign-ins to the signed stores the person added, all under one name (see
/// `store_account`).
pub const ADDED_STORES: &str = "added-stores"; // (not shown)
/// The key itch.io gave this app for the person's account, which lasts until they sign out or
/// take it back on itch.io (see `itch_account`).
pub const ITCH: &str = "itch"; // (not shown)
const STORES: [(&str, &str); 8] = [
    (AMAZON, "Amazon Games sign-in"),         // (not shown)
    (EPIC, "Epic Games sign-in"),             // (not shown)
    (GOG, "GOG sign-in"),                     // (not shown)
    (ITCH, "itch.io sign-in"),                // (not shown)
    (STEAM_KEY, "Steam Web API key"),         // (not shown)
    (STEAMGRIDDB_KEY, "SteamGridDB API key"), // (not shown)
    (ITAD_KEY, "IsThereAnyDeal API key"),     // (not shown)
    (ADDED_STORES, "Stores you added"),       // (not shown)
];

/// What the person sees an entry called in their keyring's own list.
#[cfg(any(test, all(feature = "keyring", not(any(target_os = "android", target_os = "ios")))))]
fn label(name: &str) -> &str {
    KEPT.iter()
        .map(|(kept, label, _)| (*kept, *label))
        .chain(STORES)
        .find(|(kept, _)| *kept == name)
        .map_or(name, |(_, label)| label)
}

/// What is known of one sign-in's place in the keyring, this run.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Known {
    /// The keyring holds exactly this.
    Kept(String),
    /// The keyring holds nothing under the name.
    Absent,
    /// The keyring could not be asked: what it holds, if anything, is left alone
    /// until the person signs in or out.
    Unread,
    /// The keyring would not take it, or did not answer in time. It stays in the
    /// settings file and the keyring is not asked again this run: asked at every
    /// save, a keyring waiting on its own password prompt would hold up each one.
    GivenUp,
}

/// Before the name of a store in the settings' `signed_out`: see [`Keeper`]'s `away`.
const AWAY: &str = "keyring:"; // (not shown)

/// How long the keyring is waited for when the settings are first read, and for each
/// change after that. A locked keyring asks for its password and waits for as long as
/// that takes; Crumpet Market does not wait with it.
pub const AT_START: std::time::Duration = std::time::Duration::from_secs(5);
const A_CHANGE: std::time::Duration = std::time::Duration::from_secs(3);

type Job = Box<dyn FnOnce() + Send>;

/// The settings' sign-ins and the vault they are kept in: what moves between the
/// two, and when. The keyring is asked once when the settings are read, and after
/// that only when a sign-in changes, never at an ordinary save.
pub struct Keeper {
    vault: std::sync::Arc<dyn Vault>,
    known: Mutex<BTreeMap<&'static str, Known>>,
    /// Sign-ins the person signed out of while the keyring could not be told. Written
    /// in the settings (`signed_out`), and forgotten there at the next start: without
    /// this, what the keyring still held would sign them in again.
    owed: Mutex<Vec<&'static str>>,
    /// Stores signed out of while there was no keyring to tell: it may still hold a key
    /// from before. Told when it is back, unless the person has signed in again since,
    /// which the file then says. Written in the settings beside the others, each with
    /// [`AWAY`] before its name.
    away: Mutex<Vec<&'static str>>,
    moving: Mutex<bool>,
    /// How long a change waits for the keyring.
    patience: std::time::Duration,
    /// The one thread that speaks to the keyring, given its work in order: a call
    /// that was given up on can then never land after a later one.
    worker: Mutex<Option<std::sync::mpsc::Sender<Job>>>,
    /// The call that was given up on and is still under way, if there is one. Until
    /// it is done the keyring is not asked anything more, and not waited for again.
    stuck: Mutex<Option<std::sync::Arc<std::sync::atomic::AtomicBool>>>,
    /// See [`Keeper::was_refused`].
    refused: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// What each sign-in was when last looked at, where the vault is a file: one that
    /// was there and is now empty was signed out of.
    seen: Mutex<BTreeMap<&'static str, bool>>,
    /// Stores whose key the keyring did not take this run: it is in the private file, and
    /// the keyring is not asked about it again before the next start, which moves it. (A
    /// locked one would show its password prompt each time.)
    aside: Mutex<Vec<&'static str>>,
    /// How often each store was signed out of this run. Held while a key goes into the
    /// private file or out of it: one that was still on its way to the keyring when the
    /// person signed out is not kept after all.
    forgotten: std::sync::Arc<Mutex<BTreeMap<&'static str, u32>>>,
}

/// How often a store was signed out of.
fn times(forgotten: &BTreeMap<&'static str, u32>, name: &str) -> u32 {
    forgotten.get(name).copied().unwrap_or_default()
}

impl Keeper {
    pub fn new(vault: std::sync::Arc<dyn Vault>) -> Keeper {
        Keeper {
            vault,
            known: Mutex::default(),
            owed: Mutex::default(),
            away: Mutex::default(),
            moving: Mutex::default(),
            patience: A_CHANGE,
            worker: Mutex::default(),
            stuck: Mutex::default(),
            refused: std::sync::Arc::default(),
            seen: Mutex::default(),
            aside: Mutex::default(),
            forgotten: std::sync::Arc::default(),
        }
    }

    /// `work`, if the keyring does it within `wait`: `None` when it does not, or when
    /// an earlier call is still waiting on it (a locked keyring holds every call up
    /// alike, so the second is not waited for as well).
    fn ask<T: Send + 'static>(
        &self,
        wait: std::time::Duration,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Option<T> {
        use std::sync::atomic::{AtomicBool, Ordering};
        let mut stuck = self.stuck.lock().unwrap();
        if stuck.as_ref().is_some_and(|done| !done.load(Ordering::SeqCst)) {
            return None;
        }
        *stuck = None;
        let (answered, answer) = std::sync::mpsc::channel();
        let done = std::sync::Arc::new(AtomicBool::new(false));
        let finished = done.clone();
        let job: Job = Box::new(move || {
            let out = work();
            finished.store(true, Ordering::SeqCst);
            let _ = answered.send(out);
        });
        let mut worker = self.worker.lock().unwrap();
        let unsent = match worker.as_ref() {
            Some(jobs) => jobs.send(job).err().map(|std::sync::mpsc::SendError(job)| job),
            None => Some(job),
        };
        // No worker yet, or it has gone: one is started with this as its first.
        if let Some(job) = unsent {
            Self::start_worker(&mut worker, job);
        }
        drop(worker);
        match answer.recv_timeout(wait) {
            Ok(out) => Some(out),
            Err(_) => {
                *stuck = Some(done);
                None
            }
        }
    }

    /// Is an answer still on its way that was no longer waited for? Not so after a refusal.
    pub(crate) fn owes_an_answer(&self) -> bool {
        let stuck = self.stuck.lock().unwrap();
        stuck.as_ref().is_some_and(|done| !done.load(std::sync::atomic::Ordering::SeqCst))
    }

    /// Was the last answer to [`Keeper::look`], waited for or not, that it may not be known?
    /// The person closed the keyring's own question, say.
    pub(crate) fn was_refused(&self) -> bool {
        self.refused.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// One that waits only this long for an answer.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn with_patience(vault: std::sync::Arc<dyn Vault>, patience: std::time::Duration) -> Keeper {
        Keeper { patience, ..Keeper::new(vault) }
    }

    fn start_worker(worker: &mut Option<std::sync::mpsc::Sender<Job>>, first: Job) {
        let (jobs, todo) = std::sync::mpsc::channel::<Job>();
        let started = std::thread::Builder::new()
            .name("keyring".into())
            .spawn(move || {
                for job in todo {
                    job();
                }
            })
            .is_ok();
        if started && jobs.send(first).is_ok() {
            *worker = Some(jobs);
        }
    }

    pub fn place(&self) -> Place {
        self.vault.place()
    }

    /// Sign-ins the keyring could not be told to forget yet, as the library file says them
    /// (`SignIns::signed_out`): for an app that keeps nothing else of what is in the
    /// keyring, and so has nothing to `stow`.
    pub fn owed(&self) -> Vec<String> {
        self.with_away(&self.owed.lock().unwrap())
    }

    /// `owed` as the settings say it, with the stores a keyring is still to be told of.
    fn with_away(&self, owed: &[&'static str]) -> Vec<String> {
        let away = self.away.lock().unwrap();
        let away = away.iter().map(|name| format!("{AWAY}{name}"));
        owed.iter().map(|name| name.to_string()).chain(away).collect()
    }

    /// The keyring is in use and every sign-in is where it should be: none unread,
    /// none refused, none still owed a forgetting, none waiting in the private file.
    pub fn all_in_keyring(&self) -> bool {
        self.place() == Place::Keyring
            && self.owed.lock().unwrap().is_empty()
            && self.away.lock().unwrap().is_empty()
            && self.vault.waiting().is_empty()
            && self.known.lock().unwrap().values().all(|known| matches!(known, Known::Kept(_) | Known::Absent))
    }

    /// The keyring is there and did not do as asked: locked, or it refused.
    pub fn in_trouble(&self) -> bool {
        self.place() == Place::Keyring && !self.all_in_keyring() && !self.moving()
    }

    /// A sign-in read from the settings file is waiting to move into the keyring:
    /// whoever read the settings saves them once, so that it does.
    pub fn moving(&self) -> bool {
        self.place() == Place::Keyring && *self.moving.lock().unwrap()
    }
}

impl Keeper {
    /// The private file, where it has this store's key because the keyring did not take it
    /// this run. (It may have since: a prompt answered late moves it.)
    fn set_aside(&self, name: &str) -> Option<(&FileVault, String)> {
        let file = self.vault.aside().filter(|_| self.aside.lock().unwrap().contains(&name))?;
        Some((file, file.get(name).ok()??))
    }

    /// Keep a store's key to the person's account: in the keyring, or in the private file
    /// `secrets.json` where there is none or it did not take the key. A computer or a TV
    /// that logs in by itself has a locked keyring, and whoever has just been through a
    /// store's sign-in page is not to lose that for it. [`Keeper::in_trouble`] then says so,
    /// and the next start moves the key. An error when it could not be kept: the person is
    /// then not signed in, and is told.
    pub fn put(&self, name: &'static str, value: &str) -> Result<()> {
        self.put_since(name, value, self.sign_outs(name))
    }

    /// How often the person has signed out of this store in this run.
    pub fn sign_outs(&self, name: &str) -> u32 {
        times(&self.forgotten.lock().unwrap(), name)
    }

    /// [`Keeper::put`] for a key that was renewed rather than signed in with. `sign_outs` is
    /// what [`Keeper::sign_outs`] said before the old one was read: if the person has signed
    /// out since, however briefly ago, the new one is not kept (`Error::Cancelled`).
    pub fn put_since(&self, name: &'static str, value: &str, sign_outs: u32) -> Result<()> {
        if self.sign_outs(name) != sign_outs {
            return Err(crumpet_fetch::error::Error::Cancelled);
        }
        let answer = match self.set_aside(name) {
            Some(_) => None,
            None => {
                let (vault, given) = (self.vault.clone(), value.to_string());
                let forgotten = self.forgotten.clone();
                self.ask(self.patience, move || {
                    // Looked at once more when it is this one's turn with the keyring: a
                    // sign-out may have had its own turn first, and nothing would remove
                    // what is put there after it. (One that comes later removes it.)
                    let now = times(&forgotten.lock().unwrap(), name);
                    match now == sign_outs {
                        true => vault.set(name, &given),
                        false => Err(crumpet_fetch::error::Error::Cancelled),
                    }
                })
            }
        };
        let forgotten = self.forgotten.lock().unwrap();
        if times(&forgotten, name) != sign_outs {
            return Err(crumpet_fetch::error::Error::Cancelled);
        }
        match (answer, self.vault.aside()) {
            (Some(Ok(())), _) => {}
            (_, Some(file)) => {
                file.set(name, value)?;
                self.use_from_file(name);
            }
            (Some(refused), None) => refused?,
            (None, None) => {
                return Err(crumpet_fetch::error::Error::Unsupported("The system's keyring did not answer.".into()));
            }
        }
        self.owed.lock().unwrap().retain(|other| *other != name);
        self.away.lock().unwrap().retain(|other| *other != name);
        Ok(())
    }

    fn use_from_file(&self, name: &'static str) {
        let mut aside = self.aside.lock().unwrap();
        if !aside.contains(&name) {
            aside.push(name);
        }
    }

    /// A store's key, if one is kept. `None` too when the keyring could not be asked.
    pub fn take(&self, name: &'static str) -> Option<String> {
        self.look(name).flatten()
    }

    /// A store's key as it is kept now, telling "nothing is kept" (`Some(None)`) from
    /// "the keyring could not be asked" (`None`).
    pub fn look(&self, name: &'static str) -> Option<Option<String>> {
        let signed_out = || {
            let away = self.place() == Place::Keyring && self.away.lock().unwrap().contains(&name);
            away || self.owed.lock().unwrap().contains(&name)
        };
        let before = self.sign_outs(name);
        if signed_out() {
            return Some(None);
        }
        if let Some((_, kept)) = self.set_aside(name) {
            return Some(Some(kept));
        }
        let vault = self.vault.clone();
        let refused = self.refused.clone();
        let asked = move || {
            let kept = vault.get(name);
            refused.store(kept.is_err(), std::sync::atomic::Ordering::SeqCst);
            kept
        };
        let kept = self.ask(self.patience, asked).and_then(|kept| kept.ok());
        // (The person may have signed out while the keyring was waited for, and that may be
        // over and done with by now: then nothing is owed any more.)
        if signed_out() || self.sign_outs(name) != before {
            Some(None)
        } else {
            kept
        }
    }

    /// Signed out of a store: its key is forgotten, now or, where the keyring cannot
    /// be told now, at the next start (the next save writes that it is owed). Without a
    /// keyring, one that comes back is told then: it may hold a key from before.
    pub fn forget(&self, name: &'static str) {
        {
            // Written down before the keyring is asked, which may take long: whoever looks
            // meanwhile, to renew the key say, finds the person signed out. The private file
            // is cleared now too, whenever the keyring can be: nothing encrypts it. (Where
            // that fails, what is owed clears both.)
            let mut forgotten = self.forgotten.lock().unwrap();
            *forgotten.entry(name).or_default() += 1;
            let mut owed = self.owed.lock().unwrap();
            if !owed.contains(&name) {
                owed.push(name);
            }
            let _ = self.vault.aside().map(|file| file.forget(name));
        }
        if self.place() == Place::File {
            let mut away = self.away.lock().unwrap();
            if !away.contains(&name) {
                away.push(name);
            }
        }
        let vault = self.vault.clone();
        if matches!(self.ask(self.patience, move || vault.forget(name)), Some(Ok(()))) {
            self.owed.lock().unwrap().retain(|other| *other != name);
        }
    }

    /// A sign-out that could not be written down did not happen: what [`Keeper::forget`] still
    /// owed is not carried out later, and the key is there again if the keyring has it. (It still
    /// counts for a key that was being renewed right then, which is not kept.)
    pub fn not_forgotten(&self, name: &'static str) {
        self.owed.lock().unwrap().retain(|other| *other != name);
        self.away.lock().unwrap().retain(|other| *other != name);
    }

    /// After the settings are read. With a keyring: a sign-out still owed is carried
    /// out, a sign-in still written in the settings file is noted to be moved (see
    /// [`Keeper::moving`]), and one the keyring holds is brought into the settings in
    /// memory, where the rest of Crumpet Market looks for it. The keyring is waited for no
    /// longer than `wait`: past that, the person is signed out for this run and
    /// nothing the keyring holds is touched. With a file for a vault nothing moves:
    /// the settings file is that private file.
    pub fn fill(&self, settings: &mut SignIns, wait: std::time::Duration) {
        let named = |name: &str| {
            KEPT.iter()
                .map(|(kept, _, _)| *kept)
                .chain(STORES.iter().map(|(store, _)| *store))
                .find(|kept| *kept == name)
        };
        *self.owed.lock().unwrap() = settings.signed_out.iter().filter_map(|name| named(name)).collect();
        *self.away.lock().unwrap() =
            settings.signed_out.iter().filter_map(|name| name.strip_prefix(AWAY).and_then(named)).collect();
        let mut seen = self.seen.lock().unwrap();
        for (name, _, field) in KEPT {
            seen.insert(name, !field(settings).is_empty());
        }
        drop(seen);
        // A store signed out of while its key could not be forgotten: now it is.
        for (store, _) in STORES {
            if self.owed.lock().unwrap().contains(&store) {
                let vault = self.vault.clone();
                if matches!(self.ask(wait, move || vault.forget(store)), Some(Ok(()))) {
                    self.owed.lock().unwrap().retain(|other| *other != store);
                    // Only the private file was told: the keyring is, once it is back.
                    let mut away = self.away.lock().unwrap();
                    if self.place() == Place::File && !away.contains(&store) {
                        away.push(store);
                    }
                }
            }
        }
        if self.place() != Place::Keyring {
            return;
        }
        // Signed out of while there was no keyring: it is told now. (Signed in again
        // since, the private file says so, and that is what the keyring takes over.)
        let away: Vec<&'static str> = self.away.lock().unwrap().clone();
        for store in away {
            let vault = self.vault.clone();
            let told = self.ask(wait, move || match vault.waiting().iter().any(|name| name == store) {
                true => Ok(()),
                false => vault.forget(store),
            });
            if matches!(told, Some(Ok(()))) {
                self.away.lock().unwrap().retain(|other| *other != store);
            }
        }
        let owed: Vec<&'static str> = self.owed.lock().unwrap().clone();
        let mut in_file: Vec<&'static str> = Vec::new();
        for (name, _, field) in KEPT {
            if !field(settings).is_empty() {
                in_file.push(name);
            }
        }
        let vault = self.vault.clone();
        let asked = {
            let (owed, in_file) = (owed.clone(), in_file.clone());
            self.ask(wait, move || {
                let mut found: Vec<(&'static str, Known, Option<String>, bool)> = Vec::new();
                for (name, _, _) in KEPT {
                    // Signed out of while the keyring could not be told: now it is.
                    let mut still_owed = false;
                    if owed.contains(&name) {
                        still_owed = vault.forget(name).is_err();
                    }
                    if in_file.contains(&name) {
                        // The file's own stands, and moves at the next save.
                        found.push((name, Known::Absent, None, still_owed));
                        continue;
                    }
                    if still_owed {
                        found.push((name, Known::Unread, None, true));
                        continue;
                    }
                    found.push(match vault.get(name) {
                        Ok(Some(kept)) => (name, Known::Kept(kept.clone()), Some(kept), false),
                        Ok(None) => (name, Known::Absent, None, false),
                        Err(_) => (name, Known::Unread, None, false),
                    });
                }
                found
            })
        };
        let mut known = self.known.lock().unwrap();
        match asked {
            Some(found) => {
                let mut owed = self.owed.lock().unwrap();
                // (What is owed to a store was seen to above, and stands.)
                owed.retain(|name| STORES.iter().any(|(store, _)| store == name));
                for (name, state, value, still_owed) in found {
                    if still_owed {
                        owed.push(name);
                    }
                    if let (Some(value), Some((_, _, field))) = (value, KEPT.iter().find(|(kept, _, _)| *kept == name))
                    {
                        *field(settings) = value;
                    }
                    known.insert(name, state);
                }
            }
            // It did not answer in time: nothing is known, and nothing is touched.
            None => KEPT.iter().for_each(|(name, _, _)| {
                known.insert(name, if in_file.contains(name) { Known::GivenUp } else { Known::Unread });
            }),
        }
        *self.moving.lock().unwrap() = !in_file.is_empty() && known.values().any(|k| *k == Known::Absent);
        settings.signed_out = self.owed();
        // The stores' keys kept in the private file while there was no keyring move into
        // it now. One it does not take stays where it is, and is used from there.
        if !self.vault.waiting().is_empty() {
            let vault = self.vault.clone();
            let _ = self.ask(wait, move || vault.take_over());
            let waiting = self.vault.waiting();
            for (store, _) in STORES.iter().filter(|(store, _)| waiting.iter().any(|name| name == store)) {
                self.use_from_file(store);
            }
        }
    }

    /// Before the settings are saved: the state as it should be written to disk. With
    /// a keyring, a sign-in the keyring holds is left out of the file, a new or
    /// changed one is put there first (and stays in the file if the keyring will not
    /// take it, so that it is never lost), and one the person signed out of is
    /// forgotten there. A sign-in that has not changed costs the keyring nothing.
    pub fn stow(&self, sign_ins: &SignIns) -> SignIns {
        let mut written = sign_ins.clone();
        let keyring = self.place() == Place::Keyring;
        let mut known = self.known.lock().unwrap();
        let mut owed = self.owed.lock().unwrap();
        let mut seen = self.seen.lock().unwrap();
        for (name, _, field) in KEPT {
            let value = field(&mut written);
            let was_there = seen.insert(name, !value.is_empty()).unwrap_or(false);
            if !keyring {
                // A file for a vault. Signed out of now: a keyring that comes back
                // may still hold it, and is told then.
                // (Signed in again instead, the file's own wins when the keyring is
                // back, and what it held is replaced then.)
                if value.is_empty() && was_there && !owed.contains(&name) {
                    owed.push(name);
                }
                continue;
            }
            let before = known.get(name).cloned().unwrap_or(Known::Unread);
            if !value.is_empty() {
                match before {
                    Known::Kept(kept) if kept == *value => value.clear(),
                    Known::GivenUp => {}
                    _ => {
                        let (vault, put) = (self.vault.clone(), value.clone());
                        match self.ask(self.patience, move || vault.set(name, &put)) {
                            Some(Ok(())) => {
                                known.insert(name, Known::Kept(value.clone()));
                                owed.retain(|other| *other != name);
                                value.clear();
                            }
                            _ => {
                                known.insert(name, Known::GivenUp);
                            }
                        }
                    }
                }
            } else if matches!(before, Known::Kept(_) | Known::GivenUp) {
                // Signed out of. (Empty and unread since the start is not that; and one
                // the keyring would not take may still be there from before.)
                let vault = self.vault.clone();
                match self.ask(self.patience, move || vault.forget(name)) {
                    Some(Ok(())) => {
                        known.insert(name, Known::Absent);
                        owed.retain(|other| *other != name);
                    }
                    _ => {
                        known.insert(name, Known::Unread);
                        if !owed.contains(&name) {
                            owed.push(name);
                        }
                    }
                }
            }
        }
        *self.moving.lock().unwrap() = false;
        written.signed_out = self.with_away(&owed);
        written
    }
}

/// Added to a name in the private file, beside it: that key was put there by a copy that
/// moves the file's keys into a keyring as soon as one answers. So a keyring's own key
/// under the same name is an older one. (Without it nobody can say which is newer: the
/// file may have lain there since before the keyring was installed.)
const NEWER: &str = " (newer than the keyring's)"; // (not shown)

/// A vault that is a file only the person can read: names and what is kept under
/// them, as JSON.
pub struct FileVault {
    path: PathBuf,
    // One change at a time: each reads the file, changes it and writes it whole. (And
    // one app at a time: see `crumpet_fetch::turn`.)
    turn: Mutex<()>,
}

impl FileVault {
    pub fn new(path: PathBuf) -> FileVault {
        FileVault { path, turn: Mutex::new(()) }
    }

    fn read(&self) -> Result<BTreeMap<String, String>> {
        match std::fs::read_to_string(&self.path) {
            Ok(text) => Ok(serde_json::from_str(&text)?),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
            Err(e) => Err(e.into()),
        }
    }

    fn write(&self, kept: &BTreeMap<String, String>) -> Result<()> {
        if kept.is_empty() {
            return match std::fs::remove_file(&self.path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
                _ => Ok(()),
            };
        }
        crumpet_fetch::library::write_private(&self.path, serde_json::to_string_pretty(kept)?.as_bytes())
    }
}

impl FileVault {
    /// Forget what is kept under `name`, if it is this and nothing newer: for whoever asked
    /// the keyring first, which may have waited long for its password.
    fn forget_same(&self, name: &str, value: &str) -> Result<()> {
        let _turn = self.turn.lock().unwrap();
        let _other_apps = crumpet_fetch::turn::Turn::wait(&self.path);
        let mut kept = self.read()?;
        if kept.get(name).is_some_and(|there| there == value) {
            kept.remove(name);
            kept.remove(&format!("{name}{NEWER}"));
            self.write(&kept)?;
        }
        Ok(())
    }
}

impl Vault for FileVault {
    fn place(&self) -> Place {
        Place::File
    }

    fn get(&self, name: &str) -> Result<Option<String>> {
        Ok(self.read()?.remove(name))
    }

    fn set(&self, name: &str, value: &str) -> Result<()> {
        let _turn = self.turn.lock().unwrap();
        let _other_apps = crumpet_fetch::turn::Turn::wait(&self.path);
        let mut kept = self.read()?;
        kept.insert(name.to_string(), value.to_string());
        kept.insert(format!("{name}{NEWER}"), "yes".to_string()); // (not shown)
        self.write(&kept)
    }

    fn forget(&self, name: &str) -> Result<()> {
        let _turn = self.turn.lock().unwrap();
        let _other_apps = crumpet_fetch::turn::Turn::wait(&self.path);
        let mut kept = self.read()?;
        let newer = kept.remove(&format!("{name}{NEWER}")).is_some();
        if kept.remove(name).is_some() || newer {
            self.write(&kept)?;
        }
        Ok(())
    }
}

/// A keyring, and the private file that was used while none answered: what is still in
/// the file moves into the keyring, and goes from the file only once the keyring has
/// taken it. Until then it is used from the file, and forgetting forgets it in both.
pub struct Together {
    keyring: std::sync::Arc<dyn Vault>,
    file: FileVault,
}

impl Together {
    pub fn new(keyring: std::sync::Arc<dyn Vault>, file: FileVault) -> Together {
        Together { keyring, file }
    }

    /// The key kept under `name`, moved into the keyring if it was in the file.
    fn moved(&self, name: &str) -> Result<Option<String>> {
        let kept = self.file.read().unwrap_or_default();
        let Some(in_file) = kept.get(name) else { return self.keyring.get(name) };
        if !kept.contains_key(&format!("{name}{NEWER}")) {
            // Which of the two is newer is not known where both have one. Taken to be the
            // keyring's: a person who installed a keyring and found themselves signed out
            // has signed in again since.
            if let Some(own) = self.keyring.get(name)? {
                self.file.forget_same(name, in_file)?;
                return Ok(Some(own));
            }
        }
        self.keyring.set(name, in_file)?;
        self.file.forget_same(name, in_file)?;
        Ok(Some(in_file.clone()))
    }
}

impl Vault for Together {
    fn place(&self) -> Place {
        self.keyring.place()
    }

    fn get(&self, name: &str) -> Result<Option<String>> {
        // The keyring refusing does not sign the person out: the file still has it.
        self.moved(name).or_else(|refused| self.file.get(name)?.map(Some).ok_or(refused))
    }

    fn set(&self, name: &str, value: &str) -> Result<()> {
        let before = self.file.get(name).ok().flatten();
        self.keyring.set(name, value)?;
        // What was in the file before is the older one.
        for old in before.iter().map(String::as_str).chain([value]) {
            self.file.forget_same(name, old)?;
        }
        Ok(())
    }

    fn aside(&self) -> Option<&FileVault> {
        Some(&self.file)
    }

    fn forget(&self, name: &str) -> Result<()> {
        // Both are tried, whatever either says.
        let file = self.file.forget(name);
        self.keyring.forget(name).and(file)
    }

    fn waiting(&self) -> Vec<String> {
        self.file.read().unwrap_or_default().into_keys().filter(|name| !name.ends_with(NEWER)).collect()
    }

    fn take_over(&self) -> Result<()> {
        self.waiting().iter().try_for_each(|name| self.moved(name).map(|_| ()))
    }
}

/// The name sign-ins are kept under in the system's keyring: shared by every
/// Crumpet app, so one sign-in serves them all.
#[cfg(all(feature = "keyring", not(any(target_os = "android", target_os = "ios"))))]
const SERVICE: &str = "Crumpet"; // (not shown)
/// The name Bilby kept them under, before it became Crumpet Store.
#[cfg(all(feature = "keyring", not(any(target_os = "android", target_os = "ios"))))]
const BILBY_SERVICE: &str = "Bilby"; // (not shown)

/// The system's keyring, with this install's own id on every entry.
#[cfg(all(feature = "keyring", not(any(target_os = "android", target_os = "ios"))))]
pub struct Keyring {
    id: String,
}

#[cfg(all(feature = "keyring", not(any(target_os = "android", target_os = "ios"))))]
impl Keyring {
    /// The keyring, if one answers. (Asked once for the life of the program: a
    /// keyring installed meanwhile is found the next time Crumpet Market starts.)
    pub fn new(id: &str) -> Option<Keyring> {
        let fit = !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
        (fit && keyring::Entry::store_status().is_ok()).then(|| Keyring { id: id.to_string() })
    }

    fn entry(&self, name: &str) -> Result<keyring::Entry> {
        // In the keyring's own list the entry reads "keyring:GitHub sign-in (…)@Crumpet":
        // which sign-in, of which install, kept for every Crumpet app. These words are
        // also what it is found by.
        self.entry_of(SERVICE, name)
    }

    fn entry_of(&self, service: &str, name: &str) -> Result<keyring::Entry> {
        keyring::Entry::new(service, &format!("{} ({})", label(name), self.id)).map_err(said)
    }
}

#[cfg(all(feature = "keyring", not(any(target_os = "android", target_os = "ios"))))]
fn said(error: keyring::Error) -> crumpet_fetch::error::Error {
    crumpet_fetch::error::Error::Unsupported(format!("The system's keyring could not be used: {error}"))
}

#[cfg(all(feature = "keyring", not(any(target_os = "android", target_os = "ios"))))]
impl Vault for Keyring {
    fn place(&self) -> Place {
        Place::Keyring
    }

    fn get(&self, name: &str) -> Result<Option<String>> {
        match self.entry(name)?.get_password() {
            Ok(kept) => return Ok(Some(kept)),
            Err(keyring::Error::NoEntry) => {}
            Err(e) => return Err(said(e)),
        }
        // Kept by Bilby, before it became Crumpet Store: moved under Crumpet's name the
        // first time it is wanted. (Where it cannot be written there, it is still used,
        // and moved another time.) [Not run against a real keyring here.]
        let old = self.entry_of(BILBY_SERVICE, name)?;
        match old.get_password() {
            Ok(kept) => {
                if self.set(name, &kept).is_ok() {
                    let _ = old.delete_credential();
                }
                Ok(Some(kept))
            }
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(said(e)),
        }
    }

    fn set(&self, name: &str, value: &str) -> Result<()> {
        self.entry(name)?.set_password(value).map_err(said)
    }

    fn forget(&self, name: &str) -> Result<()> {
        // Bilby's copy too, where it was never moved.
        let _ = self.entry_of(BILBY_SERVICE, name)?.delete_credential();
        match self.entry(name)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(said(e)),
        }
    }
}

/// The vault for this install: the system's keyring where one answers, with what a
/// private file held while none did ([`Together`]), else that file. (The settings' own sign-ins, without a keyring, stay in the settings file,
/// which is such a file already; `secrets.json` is for what has no place there.)
pub fn open(config: &Path, id: &str) -> std::sync::Arc<dyn Vault> {
    #[cfg(all(feature = "keyring", not(any(target_os = "android", target_os = "ios"))))]
    if let Some(keyring) = Keyring::new(id) {
        return std::sync::Arc::new(Together::new(
            std::sync::Arc::new(keyring),
            FileVault::new(config.join("secrets.json")),
        ));
    }
    let _ = id;
    std::sync::Arc::new(FileVault::new(config.join("secrets.json")))
}

/// A keyring to install, with the ids it goes by where Crumpet Market has checked them.
struct KeyringApp {
    name: &'static str,
    summary: &'static str,
    ids: &'static [&'static str],
    /// KDE's own: first on a Plasma desktop, last elsewhere.
    plasma: bool,
}

/// [The package names were looked up in the real catalogs of Arch, Debian 13 and
/// Fedora on 2026-12-04; openSUSE's are taken to be the same and were not looked up.
/// KWallet goes by a different name on each system, and is offered only where its
/// name was checked.]
const KEYRING_APPS: [KeyringApp; 3] = [
    KeyringApp {
        name: "GNOME Keyring", // (not shown) a name, the same in every language
        summary: "Keeps sign-ins encrypted and opens with your login. Works on any desktop.",
        ids: &["pacman:gnome-keyring", "apt:gnome-keyring", "dnf:gnome-keyring", "zypper:gnome-keyring"],
        plasma: false,
    },
    KeyringApp {
        name: "KWallet",
        summary: "KDE's own keyring: keeps sign-ins encrypted and opens with your login.",
        ids: &["pacman:kwallet"],
        plasma: true,
    },
    KeyringApp {
        name: "KeePassXC",
        summary: "A password manager that can keep other apps' sign-ins too, once that is switched on in its settings.",
        ids: &[
            "pacman:keepassxc",
            "apt:keepassxc",
            "dnf:keepassxc",
            "zypper:keepassxc",
            "flathub:org.keepassxc.KeePassXC",
        ],
        plasma: false,
    },
];

/// The keyrings this system can install, the one made for its desktop first: what is
/// offered where no keyring answered. Empty where the system brings its own (Windows,
/// a Mac, a phone) or none of them can be had from the sources in use.
pub fn keyring_apps(
    sources: &[crumpet_fetch::model::SourceKind],
    platform: &crumpet_fetch::platform::Platform,
    plasma: bool,
) -> Vec<crumpet_fetch::model::AppSummary> {
    if platform.linux.is_none() {
        return Vec::new();
    }
    let mut apps: Vec<(bool, crumpet_fetch::model::AppSummary)> = KEYRING_APPS
        .iter()
        .filter_map(|keyring| {
            let id = keyring
                .ids
                .iter()
                .filter_map(|id| crumpet_fetch::model::AppId::parse(id))
                .find(|id| sources.contains(&id.source))?;
            let mut app = crumpet_fetch::model::AppSummary::new(id, keyring.name.to_string());
            app.summary = keyring.summary.to_string();
            Some((keyring.plasma == plasma, app))
        })
        .collect();
    // (Stable: within each half the order above stands.)
    apps.sort_by_key(|(fits, _)| !fits);
    if !plasma {
        // KDE's own goes last off KDE, after the two that suit any desktop.
        apps.sort_by_key(|(_, app)| app.name == "KWallet");
    }
    apps.into_iter().map(|(_, app)| app).collect()
}

#[cfg(test)]
mod tests;
