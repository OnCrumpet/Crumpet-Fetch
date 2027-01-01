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
use std::sync::Mutex;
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
}

impl GogKeys {
    /// `config` is the settings folder Crumpet's apps share (`Dirs::config`).
    pub fn new(config: &Path) -> GogKeys {
        GogKeys {
            shared: config.join("gog-sign-in"), // (not shown)
            asking: Mutex::default(),
            had: Mutex::default(),
            sign_in: AtomicU64::new(0),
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
        let _asking = self.asking.lock().unwrap_or_else(|e| e.into_inner());
        let _turn = Turn::wait(&self.shared);
        let sign_in = self.sign_in();
        let kept = keeper.look(GOG);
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
        let lasting = lasting(keeper)?.ok_or_else(sign_in_first)?;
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
        let _asking = self.asking.lock().unwrap_or_else(|e| e.into_inner());
        let _turn = Turn::wait(&self.shared);
        lasting(keeper)?.map(|lasting| ask(&lasting)).transpose()
    }
}

/// The lasting key as it is kept, `None` where nobody is signed in. A keyring that does not
/// answer is another matter: just after the app has started everything asks it at once, and
/// a game's page said "Sign in to GOG" to somebody who was signed in. It is given a few
/// seconds more, and after that it is what is said.
fn lasting(keeper: &Keeper) -> Result<Option<String>> {
    let asked = Instant::now();
    loop {
        if let Some(kept) = keeper.look(GOG) {
            return Ok(kept);
        }
        if asked.elapsed() >= KEYRING_WAIT {
            return Err(Error::Unsupported("The system's keyring did not answer.".into()));
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// How long the keyring is asked again for. (Nobody's game should wait long for one that is
/// locked, which answers only once its password is typed.)
const KEYRING_WAIT: Duration = Duration::from_secs(8);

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

    /// A keyring that answers only from the third time it is asked, as one may just after
    /// the app has started; or never.
    struct Late(Mutex<u32>, u32);
    impl Vault for Late {
        fn place(&self) -> Place {
            Place::Keyring
        }
        fn get(&self, _: &str) -> Result<Option<String>> {
            let mut asked = self.0.lock().unwrap();
            *asked += 1;
            match *asked > self.1 {
                true => Ok(Some("lasting-0".into())),
                false => Err(Error::Unsupported("busy".into())),
            }
        }
        fn set(&self, _: &str, _: &str) -> Result<()> {
            Ok(())
        }
        fn forget(&self, _: &str) -> Result<()> {
            Ok(())
        }
    }

    #[test]
    fn a_keyring_that_is_slow_to_answer_is_not_somebody_signed_out() {
        let folder = Folder::new("late");
        let late = |times| Keeper::new(Arc::new(Late(Mutex::new(0), times)));
        let keys = GogKeys::new(&folder.0);
        let key = keys.with_lasting(&late(2), |lasting| Ok(lasting.to_string())).unwrap();
        assert_eq!(key.as_deref(), Some("lasting-0"));
        assert_eq!(keys.working(&Gog::default(), &late(3), HOUR).unwrap().access, "working-1");
        // One that never does is what is said, not that nobody is signed in.
        let said = GogKeys::new(&folder.0).with_lasting(&late(u32::MAX), |_| Ok(())).unwrap_err().to_string();
        assert!(said.contains("did not answer"), "{said}");
    }
}
