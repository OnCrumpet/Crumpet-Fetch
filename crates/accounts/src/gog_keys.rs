//! The keys to the person's GOG account, used by one asker at a time.
//!
//! GOG gives a new lasting key each time the old one is swapped for a working one, and
//! the old one stops working (see [`gog_account::renew`]). Two swaps at once with the
//! same key would leave the person signed out: whether both are asked for by one app
//! (an install and a game's saves), or by two Crumpet apps that share the sign-in. So
//! every use of the lasting key waits its turn here, with a lock that other apps see,
//! and reads the key only once it has the turn: it may just have been changed.
//!
//! [Tried with a stand-in for GOG that retires keys as GOG does, not with GOG itself.]

use crate::gog_account;
use crate::secrets::{Keeper, GOG};
use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::http::Http;
use crumpet_fetch::told::{Account, Action, Told};
use crumpet_fetch::turn::Turn;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// A working key this app had from GOG.
struct Had {
    access: String,
    /// The lasting key that came with it. Another one kept since means another app
    /// has renewed the sign-in, or the person signed in to another account there.
    lasting: String,
    /// The one before it, where the new one could not be kept: what is still kept is
    /// then the old, which works no more, and that is no sign of another app.
    instead_of: Option<String>,
    when: Instant,
}

/// A working key, good for an hour from when it was had.
/// (It cannot be printed, on purpose, as [`gog_account::Keys`] cannot.)
pub struct Working {
    pub access: String,
    /// Why the lasting key that came with it could not be kept, where it could not (a
    /// locked keyring, say). The old one no longer works, so the person is in truth
    /// signed out once this working key is used up, and should be told.
    pub not_kept: Option<Error>,
}

/// One app's hold on the GOG keys the person's apps share.
pub struct GogKeys {
    /// What the lock other apps see is beside: in the settings folder they share.
    shared: PathBuf,
    /// One at a time within this app too, where a folder keeps no locks.
    asking: Mutex<()>,
    had: Mutex<Option<Had>>,
    /// Counts the sign-ins and sign-outs in this app.
    sign_in: AtomicU64,
    /// How long a late answer of the keyring is waited for, and when one last did not come.
    wait: Duration,
    in_vain: Mutex<Option<Instant>>,
}

/// Nobody else in this app or another renews the key while this is held.
type Held<'a> = (MutexGuard<'a, ()>, Turn);

impl GogKeys {
    /// `config` is the settings folder Crumpet's apps share (`Dirs::config`).
    pub fn new(config: &Path) -> GogKeys {
        GogKeys {
            shared: config.join("gog-sign-in"), // (not shown)
            asking: Mutex::default(),
            had: Mutex::default(),
            sign_in: AtomicU64::new(0),
            wait: KEYRING_WAIT,
            in_vain: Mutex::default(),
        }
    }

    /// Which sign-in this is, to tell later whether it is still the one: it changes
    /// with every [`GogKeys::changed`].
    pub fn sign_in(&self) -> u64 {
        self.sign_in.load(Ordering::SeqCst)
    }

    /// The person is signing in or out in this app, or has stopped doing so: what was
    /// had is let go of, and what is still being asked for will not be used. Returns
    /// the new [`GogKeys::sign_in`]. Never waits: it is called from the interface.
    pub fn changed(&self) -> u64 {
        let now = self.sign_in.fetch_add(1, Ordering::SeqCst) + 1;
        *self.had.lock().unwrap() = None;
        now
    }

    /// A working key had no longer ago than `no_older_than`, or else a new one, with
    /// the lasting key that comes with it kept in place of the old.
    ///
    /// Nothing is kept where the person signed out, or in as someone else, while GOG
    /// was being asked, in this app or in another.
    pub fn working(&self, http: &dyn Http, keeper: &Keeper, no_older_than: Duration) -> Result<Working> {
        let (_held, sign_in, kept) = self.look(keeper, no_older_than);
        if let Some(had) = self.had.lock().unwrap().as_ref() {
            let still_its_own = match &kept {
                // A keyring that does not answer says nothing of anybody signing out.
                None => true,
                Some(kept) => kept.as_ref() == Some(&had.lasting) || kept.is_some() && *kept == had.instead_of,
            };
            if had.when.elapsed() < no_older_than && still_its_own {
                return Ok(Working { access: had.access.clone(), not_kept: None });
            }
        }
        let lasting = kept.ok_or_else(no_answer)?.ok_or_else(sign_in_first)?;
        let keys = gog_account::renew(http, &lasting)?;
        let signed_out = || self.sign_in() != sign_in;
        if signed_out() || keeper.look(GOG).is_some_and(|now| now.as_ref() != Some(&lasting)) {
            return Err(sign_in_first());
        }
        // Kept before anything else is done with it.
        let not_kept = keeper.put(GOG, &keys.lasting).err();
        let mut had = self.had.lock().unwrap();
        if signed_out() {
            // Between the asking and the keeping: what was just kept goes again (and only
            // that: the person may have signed in anew already).
            drop(had);
            if keeper.take(GOG).as_ref() == Some(&keys.lasting) {
                keeper.forget(GOG);
            }
            return Err(sign_in_first());
        }
        *had = Some(Had {
            access: keys.access.clone(),
            lasting: keys.lasting,
            instead_of: not_kept.is_some().then_some(lasting),
            when: Instant::now(),
        });
        Ok(Working { access: keys.access, not_kept })
    }

    /// Do something with the lasting key itself, while nobody renews it: asking GOG for
    /// a key to one game's saves, which leaves the lasting one as it is. `None` where
    /// nobody is signed in.
    pub fn with_lasting<T>(&self, keeper: &Keeper, ask: impl FnOnce(&str) -> Result<T>) -> Result<Option<T>> {
        let (_held, _, kept) = self.look(keeper, Duration::ZERO);
        kept.ok_or_else(no_answer)?.map(|lasting| ask(&lasting)).transpose()
    }

    /// The turn to use the lasting key, which sign-in this is, and the key as it is kept
    /// (see [`Keeper::look`]).
    ///
    /// Just after the app has started everything asks at once, and the answer can take longer
    /// than it is waited for: a game's page then said "Sign in to GOG" to somebody who was
    /// signed in. So an answer still on its way is given a little longer, with the turn let
    /// go meanwhile, for the others and for the other app. One that was refused is not asked
    /// for again: the person may just have closed the keyring's own question.
    fn look(&self, keeper: &Keeper, no_older_than: Duration) -> (Held<'_>, u64, Option<Option<String>>) {
        let turn = || (self.asking.lock().unwrap_or_else(|e| e.into_inner()), Turn::wait(&self.shared));
        let look = || {
            let held = turn();
            let sign_in = self.sign_in();
            (held, sign_in, keeper.look(GOG))
        };
        let found = look();
        let had = self.had.lock().unwrap().as_ref().is_some_and(|had| had.when.elapsed() < no_older_than);
        if found.2.is_some() || had || !keeper.owes_an_answer() {
            return found;
        }
        drop(found);
        let asked = Instant::now();
        let in_vain = || *self.in_vain.lock().unwrap();
        while keeper.owes_an_answer() && !in_vain().is_some_and(|when| when.elapsed() < WAITED) {
            if asked.elapsed() >= self.wait {
                *self.in_vain.lock().unwrap() = Some(Instant::now());
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        // (A refusal that came late is one too, for all who waited.)
        if !keeper.owes_an_answer() && keeper.was_refused() {
            return (turn(), self.sign_in(), None);
        }
        look()
    }
}

/// How long an answer is waited for that the keyring still owes, beside the moment every
/// question to it gets. (Not long: one that is locked answers only once its password is typed.)
const KEYRING_WAIT: Duration = Duration::from_secs(5);

/// How long after one such wait in vain nobody waits like that again: opening one game asks
/// for its saves and for Galaxy, and a page for several things at once.
const WAITED: Duration = Duration::from_secs(60);

fn no_answer() -> Error {
    Error::Unsupported("The system's keyring did not answer.".into())
}

/// GOG is not signed in to, and what was asked for needs it.
fn sign_in_first() -> Error {
    Told::new("Sign in to GOG first.").action(Action::SignIn(Account::Gog)).into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secrets::{FileVault, Place, Vault};
    use std::sync::Arc;

    /// GOG as it treats keys: a swap retires the key it was given, and a retired key is
    /// refused. `meanwhile` happens while it is being asked.
    #[derive(Default)]
    struct Gog {
        swaps: Mutex<u32>,
        slow: Duration,
        meanwhile: Option<Box<dyn Fn() + Send + Sync>>,
    }

    impl Http for Gog {
        fn get(&self, url: &str) -> Result<String> {
            Err(Error::NotFound(url.into()))
        }
        fn get_private(&self, url: &str) -> Result<String> {
            let given = url.split("refresh_token=").last().unwrap_or_default().to_string();
            let mut swaps = self.swaps.lock().unwrap();
            if given != format!("lasting-{swaps}") {
                return Err(Error::Status { code: 400, url: String::new() });
            }
            std::thread::sleep(self.slow);
            *swaps += 1;
            if let Some(meanwhile) = &self.meanwhile {
                meanwhile();
            }
            Ok(format!(r#"{{"access_token":"working-{swaps}","refresh_token":"lasting-{swaps}"}}"#))
        }
        fn download(&self, url: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
            Err(Error::NotFound(url.into()))
        }
    }

    struct Folder(PathBuf);
    impl Folder {
        fn new(name: &str) -> Folder {
            let path = std::env::temp_dir().join(format!("crumpet-gog-keys-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Folder(path)
        }
        /// One of Crumpet's apps, as it finds the shared folder.
        fn app(&self) -> (GogKeys, Keeper) {
            (GogKeys::new(&self.0), Keeper::new(Arc::new(FileVault::new(self.0.join("secrets.json")))))
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    const HOUR: Duration = Duration::from_secs(3600);

    #[test]
    fn two_apps_renewing_at_once_do_not_sign_the_person_out() {
        let folder = Folder::new("two-apps");
        let gog = Arc::new(Gog { slow: Duration::from_millis(20), ..Default::default() });
        folder.app().1.put(GOG, "lasting-0").unwrap();
        let apps: Vec<_> = (0..4)
            .map(|_| {
                let ((keys, keeper), gog) = (folder.app(), gog.clone());
                std::thread::spawn(move || {
                    for _ in 0..3 {
                        keys.working(gog.as_ref(), &keeper, Duration::ZERO).map(|_| ()).unwrap();
                    }
                })
            })
            .collect();
        for app in apps {
            app.join().unwrap();
        }
        assert_eq!(*gog.swaps.lock().unwrap(), 12);
        assert_eq!(folder.app().1.take(GOG).as_deref(), Some("lasting-12"));
    }

    #[test]
    fn a_working_key_is_used_again_until_another_app_renews_the_sign_in() {
        let folder = Folder::new("again");
        let gog = Gog::default();
        let ((keys, keeper), (others, theirs)) = (folder.app(), folder.app());
        keeper.put(GOG, "lasting-0").unwrap();
        let key = |keys: &GogKeys, keeper: &Keeper, age| keys.working(&gog, keeper, age).unwrap().access;
        assert_eq!(key(&keys, &keeper, HOUR), "working-1");
        assert_eq!(key(&keys, &keeper, HOUR), "working-1");
        assert_eq!(key(&others, &theirs, HOUR), "working-2");
        assert_eq!(key(&keys, &keeper, HOUR), "working-3", "the sign-in is no longer the one it had this from");
        assert_eq!(
            keys.with_lasting(&keeper, |lasting| Ok(lasting.to_string())).unwrap().as_deref(),
            Some("lasting-3")
        );
    }

    #[test]
    fn signing_out_in_either_app_while_gog_is_asked_stays_signed_out() {
        // In the other app: the key is gone from where both keep it.
        let folder = Folder::new("signed-out");
        let (_, theirs) = folder.app();
        let gog = Gog { meanwhile: Some(Box::new(move || theirs.forget(GOG))), ..Default::default() };
        let (keys, keeper) = folder.app();
        keeper.put(GOG, "lasting-0").unwrap();
        assert!(keys.working(&gog, &keeper, HOUR).is_err());
        assert_eq!(keeper.take(GOG), None);
        assert!(keys.with_lasting(&keeper, |_| Ok(())).unwrap().is_none());
        // In this one.
        let folder = Folder::new("signed-out-here");
        let (keys, keeper) = folder.app();
        let keys = Arc::new(keys);
        let same = keys.clone();
        let gog = Gog {
            meanwhile: Some(Box::new(move || {
                same.changed();
            })),
            ..Default::default()
        };
        keeper.put(GOG, "lasting-0").unwrap();
        assert!(keys.working(&gog, &keeper, HOUR).is_err());
        assert_eq!(keeper.take(GOG).as_deref(), Some("lasting-0"), "nothing of the earlier sign-in is kept");
    }

    /// A keyring that gives what it has and takes nothing new.
    struct Full;
    impl Vault for Full {
        fn place(&self) -> Place {
            Place::Keyring
        }
        fn get(&self, _: &str) -> Result<Option<String>> {
            Ok(Some("lasting-0".into()))
        }
        fn set(&self, _: &str, _: &str) -> Result<()> {
            Err(Error::Unsupported("full".into()))
        }
        fn forget(&self, _: &str) -> Result<()> {
            Ok(())
        }
    }

    #[test]
    fn a_key_that_could_not_be_kept_is_told_of_and_used_while_it_lasts() {
        let folder = Folder::new("full");
        let (keys, keeper) = (GogKeys::new(&folder.0), Keeper::new(Arc::new(Full)));
        let gog = Gog::default();
        assert!(keys.working(&gog, &keeper, HOUR).unwrap().not_kept.is_some());
        let again = keys.working(&gog, &keeper, HOUR).unwrap();
        assert_eq!((again.access.as_str(), again.not_kept.is_none()), ("working-1", true));
    }

    /// A keyring that takes this long over its first answer, or refuses to give any.
    struct Late {
        first: Duration,
        refuses: bool,
        asked: Mutex<u32>,
    }
    impl Vault for Late {
        fn place(&self) -> Place {
            Place::Keyring
        }
        fn get(&self, _: &str) -> Result<Option<String>> {
            let first = {
                let mut asked = self.asked.lock().unwrap();
                *asked += 1;
                *asked == 1
            };
            if first {
                std::thread::sleep(self.first);
            }
            match self.refuses {
                true => Err(Error::Unsupported("dismissed".into())),
                false => Ok(Some("lasting-0".into())),
            }
        }
        fn set(&self, _: &str, _: &str) -> Result<()> {
            Ok(())
        }
        fn forget(&self, _: &str) -> Result<()> {
            Ok(())
        }
    }

    fn late(first: Duration, refuses: bool) -> (Arc<Late>, Keeper) {
        let vault = Arc::new(Late { first, refuses, asked: Mutex::new(0) });
        (vault.clone(), Keeper::with_patience(vault, Duration::from_millis(300)))
    }

    #[test]
    fn a_keyring_that_is_slow_to_answer_is_not_somebody_signed_out() {
        let folder = Folder::new("late");
        let slow = Duration::from_millis(1200);
        let keys = GogKeys::new(&folder.0);
        let key = keys.with_lasting(&late(slow, false).1, |lasting| Ok(lasting.to_string())).unwrap();
        assert_eq!(key.as_deref(), Some("lasting-0"));
        assert_eq!(keys.working(&Gog::default(), &late(slow, false).1, HOUR).unwrap().access, "working-1");
    }

    /// One that never answers is what is said, not that nobody is signed in, and those who
    /// ask at once or right after do not wait one behind the other.
    #[test]
    fn a_keyring_that_never_answers_is_waited_for_once() {
        let folder = Folder::new("never");
        let keys = GogKeys { wait: Duration::from_secs(1), ..GogKeys::new(&folder.0) };
        let (_, keeper) = late(Duration::from_secs(600), false);
        let asked = Instant::now();
        let ask = || keys.with_lasting(&keeper, |_| Ok(())).unwrap_err().to_string();
        std::thread::scope(|scope| {
            let all: Vec<_> = (0..8).map(|_| scope.spawn(ask)).collect();
            for said in all {
                assert!(said.join().unwrap().contains("did not answer"));
            }
        });
        assert!(ask().contains("did not answer"));
        assert!(asked.elapsed() < Duration::from_secs(5), "{:?}", asked.elapsed());
    }

    /// Closing the keyring's own question is an answer: it does not come back at once.
    #[test]
    fn a_keyring_that_refuses_is_not_asked_again() {
        let folder = Folder::new("refuses");
        let (vault, keeper) = late(Duration::ZERO, true);
        assert!(GogKeys::new(&folder.0).with_lasting(&keeper, |_| Ok(())).is_err());
        assert_eq!(*vault.asked.lock().unwrap(), 1);
        // Nor where the person took their time over it, for any of those who waited.
        let (vault, keeper) = late(Duration::from_millis(1200), true);
        let keys = GogKeys::new(&folder.0);
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| assert!(keys.with_lasting(&keeper, |_| Ok(())).is_err()));
            }
        });
        assert_eq!(*vault.asked.lock().unwrap(), 1);
    }
}
