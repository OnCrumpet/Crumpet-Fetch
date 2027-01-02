//! Apps for a home server (Jellyfin, Audiobookshelf), set up so that they run by
//! themselves: installing, updating, going back, sharing with the home, removing.
//!
//! ```text
//! ~/.config/containers/systemd/crumpet-<id>.container   how it is run (see `quadlet`)
//! ~/.local/share/crumpet/servers/<id>/
//!     app.json     what is installed, and what the person chose
//!     data/        what the app keeps: accounts, library, settings
//!     again/       what it makes again by itself
//!     folders/     links to the person's own folders it may see
//!     secrets/     passwords its parts have among themselves
//!     before/      the version before the last update, with its data as it was
//!     before.old/  the one before that, only until an update is through
//!     doing.json   there only while something is changed: what to finish if it is cut off
//! ```
//!
//! The apps run in Podman, as the person and never as administrator, started by systemd
//! together with the computer. [`Podman`] does it on any [`Machine`]: this computer, or
//! another one at home. A home server with TrueNAS on it does the same in its own way
//! ([`truenas`]). Which of them it is makes no difference to the store ([`Place`]).
//!
//! **An update can fail or be cut off at any point, and the app and its data are still
//! there.** The data of a server cannot be got again, and a newer version changes it in
//! ways the older one often cannot read. So the whole of it is copied before the new
//! version is let near it, the copy is on the disk before anything else happens
//! (tried: after a power cut right behind the copy, one not waited for was gone), and
//! `doing.json` says how far it got. [`Podman::mend`] finishes from there or goes back.

pub mod account;
mod alone;
mod machine;
pub mod moonlight;
#[cfg(feature = "remote")]
pub mod moonshine;
pub mod nearby;
pub mod others;
#[cfg(feature = "remote")]
mod pinned;
mod place;
mod podman;
pub mod quadlet;
#[cfg(feature = "remote")]
pub mod remote;
#[cfg(feature = "remote")]
pub mod sunshine;
#[cfg(feature = "remote")]
pub mod truenas;

pub use machine::{Here, Machine};
#[cfg(feature = "remote")]
pub use place::{AtHome, Reach};
pub use place::{Computer, Folders, Owner, Place, Pretend};
pub use podman::Podman;

use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::servers::Server;
use crumpet_fetch::told::{Action, Told, NAME};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// One app as it is set up (`app.json`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Installed {
    /// The entry of the list it was set up from.
    pub app: Server,
    /// The port it is reached at.
    pub port: u16,
    /// The person's own folders it may see, by their keys in the entry.
    #[serde(default)]
    pub folders: BTreeMap<String, String>,
    /// The other devices at home can reach it.
    #[serde(default)]
    pub shared: bool,
    /// The person stopped it: it does not start with the computer.
    #[serde(default)]
    pub off: bool,
}

impl Installed {
    pub fn of(app: Server, port: u16) -> Installed {
        Installed { app, port, ..Installed::default() }
    }

    /// The same with the version of `app`. A folder the new one would write to, and this one
    /// may only read, is not given to it: the person allowed the one and not the other.
    fn updated(&self, app: &Server) -> Installed {
        let writes =
            |app: &Server, key: &str| app.folders.iter().find(|folder| folder.key == key).map(|one| one.writes);
        let mut new = Installed { app: app.clone(), ..self.clone() };
        new.folders.retain(|key, _| match writes(app, key) {
            Some(true) => writes(&self.app, key) == Some(true),
            Some(false) => true,
            None => false,
        });
        new
    }
}

/// How an installed app is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Running,
    Starting,
    /// The person stopped it.
    Off,
    /// It should be running, and is not.
    Failed,
}

/// An installed app, as it is found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub installed: Installed,
    pub state: State,
    /// The version it can go back to.
    pub before: Option<String>,
    /// Something was cut off, and has to be finished ([`Podman::mend`]).
    pub unfinished: bool,
}

/// What is being done, for whoever shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// So many bytes are here, of about so many.
    Downloading(u64, u64),
    /// Its data is being copied, for the way back.
    Copying,
    /// It is being started, and asked whether it is up.
    Starting,
    /// The new version did not work: the one before is being put back.
    GoingBack,
}

/// Told of each step; answers whether to go on. A no is heeded while something is
/// downloaded. After that nothing is left half done.
pub type Tell<'a> = &'a mut dyn FnMut(Step) -> bool;

/// How an update ended, where the app runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Updated {
    /// It was this version already.
    Same,
    Yes,
    /// The new version did not work, so the one before runs again, with its data as it was.
    /// In the new one's own words, where it said any, why.
    WentBack(String),
}

/// What came of something that was cut off.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mended {
    /// There was nothing to finish.
    Nothing,
    Finished,
    /// The new version did not work, so the one before runs again. Why, in its own words.
    WentBack(String),
    /// It did not start for the first time, and was taken off again.
    TakenOff(String),
    /// The new version is running and does not answer yet.
    Starting,
    /// It does not run, and may have been in use since: whether to go back, or to remove it,
    /// is the person's to say.
    Stuck(String),
}

impl Mended {
    /// Can something else be done with the app now?
    fn or_why(self) -> Result<()> {
        match self {
            Mended::Starting => Err(Told::new(format!("{NAME} is still starting after its update."))
                .plain("The app is still starting after its update.")
                .detail("With a large library that can take a while. Try again when it is running.")
                .action(Action::TryAgain)
                .into()),
            Mended::Stuck(why) => Err(podman::not_running(why)),
            _ => Ok(()),
        }
    }
}

/// Did this go wrong on the way there, and says nothing of the app? What was being done is
/// left as it is then, for `mend` to finish: undone, a version that runs well would be thrown
/// away with all that was put into it.
fn away(e: &Error) -> bool {
    matches!(e, Error::Network(_) | Error::Io(_) | Error::Told(_))
}

/// The time, in seconds.
fn now() -> u64 {
    crumpet_fetch::library::now_unix()
}

/// Is that more than an hour ago, or not known? (The clocks of two devices may differ.)
fn long_ago(since: u64) -> bool {
    now().abs_diff(since) > 60 * 60
}

/// Whether apps can be set up on a computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ready {
    Yes,
    /// Podman has to be installed first (`needs::set_up_package`).
    NeedsPodman,
}

// (On Linux alone: the scripts tried here only ever run on the Linux computer the app is on,
// with its tools: `cp --reflink`, `sync -f`. What a Mac does to set apps up on another
// computer is `remote` and `truenas`, whose tests run on a Mac too.)
#[cfg(all(test, target_os = "linux"))]
mod tests;
