//! Comet, standing in for GOG Galaxy while a GOG game started from here is running, so
//! that what the game records (achievements, statistics, leaderboards) reaches the
//! person's GOG account (see `galaxy`).
//!
//! \[Two Crumpet apps each running a GOG game at once: the second game uses the Comet
//! the first app started, and loses it when the first app's game ends. Not tried.\]

use super::{GogPlay, Player};
use crate::{galaxy, install, winrun};
use crumpet_fetch::error::Error;
use std::collections::HashMap;
use std::path::Path;
use std::sync::MutexGuard;
use std::time::Duration;

/// Comet as this app runs it: running or not, how many runs of which games it is there
/// for, whether one is being started, and what it was given.
///
/// Held only for a moment at a time: fetching Comet and asking GOG are done without it,
/// so that the interface, which takes it when a game ends or the person signs out,
/// never waits on the network.
#[derive(Default)]
pub struct State {
    running: Option<galaxy::Running>,
    /// One whose last game has ended, sending what the game recorded before it ends.
    finishing: Option<galaxy::Running>,
    games: HashMap<String, usize>,
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    starting: bool,
    /// The name it passes on as the person's, asked of GOG once for each sign-in.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    name: Option<(u64, String)>,
    /// A fingerprint of the lasting key Comet was given, to tell when GOG has since
    /// given a new one.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    given: Option<Vec<u8>>,
}

/// How long Comet is given, once its last game has ended, to send GOG what the game
/// recorded and end: time to renew its key for the game too, for one played over an
/// hour.
const FINISHING: Duration = Duration::from_secs(20);

impl GogPlay {
    fn comet(&self) -> MutexGuard<'_, State> {
        self.comet.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A GOG game is about to start: Comet is started for it first, where the person is
    /// signed in to GOG and has not switched this off, unless it is running already for
    /// another game. Never in the game's way: where Comet cannot be had, the game
    /// starts all the same, and the install log says why what it records may not reach
    /// GOG.
    pub fn comet_for(&self, player: &dyn Player, id: &str, program: &Path) {
        if !id.starts_with("gog:") || galaxy::release().is_none() || player.gog_user().is_none() {
            return;
        }
        // Counted, so that the first of two games to end does not stop Comet under the
        // other (switched off since, it is still not stopped under it).
        let running = {
            let mut comet = self.comet();
            *comet.games.entry(id.to_string()).or_default() += 1;
            comet.running.as_ref().is_some_and(|running| running.alive())
        };
        if running {
            if player.uses_comet() {
                self.service_for(player, program);
            }
            self.still_given(player);
            return;
        }
        if !player.uses_comet() {
            return;
        }
        self.service_for(player, program);
        if let Err(e) = self.start_comet(player) {
            install::journal::note(format!(
                "Comet could not be started, so what this game records may not reach your GOG account: {e}"
            ));
        }
    }

    /// The game ended: Comet ends after the last game it was there for, once it has
    /// sent GOG what the game recorded last (see `galaxy::Running::finish`); it is
    /// ended outright if it is still there 20 seconds on.
    pub fn comet_done(&self, id: &str) {
        let mut comet = self.comet();
        let Some(runs) = comet.games.get_mut(id) else { return };
        *runs -= 1;
        if *runs == 0 {
            comet.games.remove(id);
        }
        if comet.games.is_empty() {
            if let Some(running) = comet.running.take() {
                running.finish(FINISHING);
                // (One still finishing from before is stopped as this takes its place.)
                comet.finishing = Some(running);
            }
        }
    }

    /// Signed out of GOG: Comet, which holds the account's keys while it runs, stops
    /// now, games or not; and what it was given is forgotten. One still starting is
    /// stopped when it is ready (by the count of sign-ins).
    pub(super) fn comet_signed_out(&self) {
        let mut comet = self.comet();
        comet.games.clear();
        comet.name = None;
        comet.given = None;
        if let Some(running) = comet.running.take() {
            running.stop();
        }
        if let Some(finishing) = comet.finishing.take() {
            finishing.stop();
        }
    }

    /// A GOG game was installed: Comet is fetched now, quietly, so that the game's first
    /// start does not wait on it. Asks over the network.
    pub fn comet_ahead(&self, player: &dyn Player) {
        if galaxy::release().is_none() || !player.uses_comet() {
            return;
        }
        if galaxy::find(player.dirs()).is_none() {
            let _ = galaxy::fetch(player.http().as_ref(), player.dirs(), &mut |_, _| true);
        }
        if galaxy::find_service(player.dirs()).is_none() {
            let _ = galaxy::fetch_service(player.http().as_ref(), player.dirs(), &mut |_, _| true);
        }
    }

    /// A Windows game set up through Proton gets Galaxy's service in its own Windows,
    /// once, before it first starts with Comet: some games look for it before they look
    /// for Comet. Never in the game's way: where it cannot be put in, the game starts
    /// all the same, the install log says why, and it is not tried again for a day, so
    /// that a start is not held up each time.
    fn service_for(&self, player: &dyn Player, program: &Path) {
        let dirs = player.dirs();
        let Some(folder) = winrun::folder_of(dirs, program) else { return };
        let prefix = folder.join("prefix"); // (not shown)
        let failed = folder.join(".galaxy-service-failed"); // (not shown)
        let lately = std::fs::metadata(&failed)
            .and_then(|kept| kept.modified())
            .is_ok_and(|when| when.elapsed().is_ok_and(|ago| ago < Duration::from_secs(24 * 3600)));
        if galaxy::has_service(&prefix) || lately {
            return;
        }
        let put = (|| {
            let runner = winrun::find_runner(dirs)
                .ok_or_else(|| Error::Unsupported("What runs Windows programs is not on this device.".into()))?;
            let service = match galaxy::find_service(dirs) {
                Some(service) => service,
                None => galaxy::fetch_service(player.http().as_ref(), dirs, &mut |_, _| true)?,
            };
            galaxy::put_service(&runner, &prefix, &service)
        })();
        match put {
            Ok(true) => {
                let _ = std::fs::remove_file(&failed);
                install::journal::note(
                    "GOG Galaxy's service was set up in this game's Windows, for games that look for it before they look for Comet.",
                );
            }
            Ok(false) => {}
            Err(e) => {
                let _ = std::fs::write(&failed, e.to_string());
                install::journal::note(format!(
                    "GOG Galaxy's service could not be set up in this game's Windows, so if the game looks for it, what it records may not reach your GOG account: {e}"
                ));
            }
        }
    }

    /// A second game, while Comet runs for a first: where GOG has since given a new
    /// lasting key, the one Comet holds no longer works, and the second game's
    /// achievements will not reach GOG. Comet is not stopped for it (the first game
    /// would lose it): the person is told, in the install log.
    #[cfg(target_os = "linux")]
    fn still_given(&self, player: &dyn Player) {
        let now = player.keeper().take(crumpet_fetch_accounts::secrets::GOG).map(|key| galaxy::fingerprint(&key));
        if now.is_some() && now != self.comet().given {
            install::journal::note(
                "This game started while another GOG game was running, after GOG renewed your sign-in: what it records may not reach your GOG account. Start it again once the other has ended.",
            );
        }
    }

    #[cfg(not(target_os = "linux"))]
    fn still_given(&self, _: &dyn Player) {}

    #[cfg(target_os = "linux")]
    fn start_comet(&self, player: &dyn Player) -> crumpet_fetch::Result<()> {
        // One start at a time; a game that comes while one is under way is served by it.
        let finishing = {
            let mut comet = self.comet();
            if comet.starting {
                return Ok(());
            }
            comet.starting = true;
            comet.finishing.take()
        };
        // One still finishing for an earlier game is ended first (it sends what it holds
        // as it does), so that a new one can listen where games look: a Comet on its way
        // out would leave this game without one.
        if let Some(finishing) = finishing {
            finishing.stop_and_wait();
        }
        let sign_in = self.keys.sign_in();
        let started = self.prepare_comet(player, sign_in);
        let mut comet = self.comet();
        comet.starting = false;
        let (running, given) = started?;
        // Every game it was for ended, or the person signed out, while it started.
        if comet.games.is_empty() || self.keys.sign_in() != sign_in {
            running.stop();
            return Err(super::sign_in_first());
        }
        comet.running = Some(running);
        comet.given = Some(given);
        Ok(())
    }

    /// Everything that takes time, without holding the state: Comet fetched where it is
    /// not here yet, the keys and name had, and Comet started with them.
    #[cfg(target_os = "linux")]
    fn prepare_comet(&self, player: &dyn Player, sign_in: u64) -> crumpet_fetch::Result<(galaxy::Running, Vec<u8>)> {
        // Galaxy itself, or a Comet another launcher started (for which account is not
        // known): games will speak to that one, and a second cannot listen beside it.
        if galaxy::port_taken() {
            return Err(Error::Unsupported(
                "Another program already stands in for GOG Galaxy on this computer, such as Heroic's Comet: what games record goes to the GOG account it was given.".into(),
            ));
        }
        let (http, dirs) = (player.http(), player.dirs());
        let program = match galaxy::find(dirs) {
            Some(program) => program,
            None => galaxy::fetch(http.as_ref(), dirs, &mut |_, _| true)?,
        };
        // The working key first: having it may swap the lasting key for a new one, and
        // Comet must be given the one that works now.
        let access = self.working(player, Duration::from_secs(30 * 60))?.access;
        let lasting = self.keys.with_lasting(player.keeper(), |lasting| Ok(lasting.to_string()))?;
        let lasting = lasting.ok_or_else(super::sign_in_first)?;
        let user = player.gog_user().ok_or_else(super::sign_in_first)?;
        let known = self.comet().name.clone().filter(|(of, _)| *of == sign_in);
        let name = match known {
            Some((_, name)) => name,
            None => {
                let name = galaxy::name(http.as_ref(), &access)?;
                self.comet().name = Some((sign_in, name.clone()));
                name
            }
        };
        // The pipe goes in the user's runtime folder, which lives in memory and only
        // they can enter; failing that, a folder of our own that only they can.
        let private = match std::env::var_os("XDG_RUNTIME_DIR").map(std::path::PathBuf::from) {
            Some(folder) if folder.is_absolute() && folder.is_dir() => folder,
            _ => {
                use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
                let folder = dirs.cache.join("comet-keys"); // (not shown)
                std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&folder)?;
                std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o700))?;
                folder
            }
        };
        let given = galaxy::fingerprint(&lasting);
        let account = galaxy::Account { access, lasting, user, name };
        let running = galaxy::start(&program, &account, &galaxy::home(dirs).join("data"), &private)?;
        Ok((running, given))
    }

    #[cfg(not(target_os = "linux"))]
    fn start_comet(&self, _: &dyn Player) -> crumpet_fetch::Result<()> {
        Err(Error::Unsupported("Comet is not made for this system.".into()))
    }
}
