//! Keeping Teacake and its engine up to date where nothing is being installed.
//!
//! Both are renewed with the next app that is installed or updated. Somebody who only opens
//! the apps they have would go on with the old ones, and with what was wrong in them:
//! Teacake 0.1.3 closed a hole that let Android apps read the desktop's password store, and
//! it stays open until the engine is set up again.

use super::{
    engines, find_runner, newest, no_other_engine, own, package_of, root, runner_home, runner_to_install_with,
};
use super::{set_up_engine, version_of, Engine, RUN};
use crate::install::Dirs;
use crate::side_program;
use crumpet_fetch::error::Result;
use crumpet_fetch::http::Http;
use crumpet_fetch::platform::Arch;
use crumpet_fetch::teacake::{Release, SAFE};
use std::time::{Duration, Instant};

/// Nobody watches this. What takes longer hangs, and would keep others from installing.
const AT_MOST: Duration = Duration::from_secs(30 * 60);

/// What came of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Renewed {
    /// There was nothing to do: they are as new as they should be, or no app needs them.
    NotNeeded,
    /// The engine is a newer one now. An app that is open goes on in the old one until it is
    /// closed.
    Yes,
    /// They are still older than they should be: what was wanted could not be fetched now, and
    /// is tried again the next time.
    StillOld,
    /// The Teacake that the system put there is older than [`SAFE`], so Android apps can reach
    /// the desktop's password store. It is the system's to update, and so for the person to do.
    SystemsIsOld,
}

/// Bring Teacake and its engine to the versions that go with this Crumpet, where an app that
/// Crumpet installed runs in them. To be called with the check for updates: where there is
/// nothing to do, nobody is asked anything over the network, and it costs a start of Teacake.
///
/// What was saved in the apps stays as it is.
pub fn renew(http: &dyn Http, dirs: &Dirs, progress: side_program::Progress) -> Result<Renewed> {
    let arch = if cfg!(target_arch = "aarch64") { Arch::Aarch64 } else { Arch::X86_64 };
    let began = Instant::now();
    let mut in_time = |done: u64, total: Option<u64>| began.elapsed() < AT_MOST && progress(done, total);
    renew_with(http, dirs, crumpet_fetch::teacake::release(arch), &mut in_time)
}

pub(super) fn renew_with(
    http: &dyn Http,
    dirs: &Dirs,
    release: Option<Release>,
    progress: side_program::Progress,
) -> Result<Renewed> {
    // (Nothing is put back that the person took away: Teacake, or its engine.)
    let in_use = has_apps(dirs) && find_runner(dirs).is_some() && own(&engines(dirs)).is_some();
    if !in_use || no_other_engine(dirs).is_err() {
        return Ok(Renewed::NotNeeded);
    }
    let before = engines(dirs);
    let runner = runner_to_install_with(http, dirs, release, progress)?;
    let mut going = || progress(0, None);
    set_up_engine(dirs, &runner, &mut going)?;

    // (Neither says so where the older one has to do.)
    let runner = newest(dirs, &runner, &mut going);
    let is = version_of(&runner, &mut going).unwrap_or_default();
    let ours = runner.starts_with(root(dirs));
    let wanted = release.filter(|_| ours).map_or(SAFE, |release| release.version);
    let old = crumpet_fetch::version::is_newer(wanted, &is);
    if old && !ours {
        return Ok(Renewed::SystemsIsOld);
    }
    let set_up_by = std::fs::read_to_string(runner_home(dirs).join("engine.version")).unwrap_or_default(); // (not shown)
    Ok(match !old && set_up_by.split_whitespace().last() == Some(is.as_str()) {
        false => Renewed::StillOld,
        true if own(&engines(dirs)) == own(&before) => Renewed::NotNeeded,
        true => Renewed::Yes,
    })
}

/// Is there an app here that runs in Teacake's own engine?
fn has_apps(dirs: &Dirs) -> bool {
    let folders = std::fs::read_dir(root(dirs)).into_iter().flatten().flatten().map(|entry| entry.path());
    folders
        .filter(|folder| package_of(folder).is_some() && folder.join(RUN).is_file())
        .any(|folder| Engine::of(&folder) == Engine::ApkStarter)
}

#[cfg(all(test, target_os = "linux"))]
mod tests;
