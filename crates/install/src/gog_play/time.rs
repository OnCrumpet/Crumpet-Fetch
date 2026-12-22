//! Telling GOG how long GOG games were played, as GOG Galaxy does, so that the time is
//! in the person's GOG account wherever they look at it (see
//! `crumpet_fetch_accounts::gog_played`).
//!
//! Each time played is written down as it goes, and told when the game ends. One GOG
//! could not be told of (no network, GOG not answering), or one cut short because the
//! app was closed before the game, waits in a file and is told the next time a game
//! ends, an app opens, or the person signs in to GOG.

use super::saves::gog_game;
use super::{GogPlay, Player};
use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::turn::Turn;
use crumpet_fetch_accounts::gog_played::{self, Session, Told};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

type Key = (String, u64, u64);

/// The times played that are still running, which are not told yet, and whether GOG is
/// being told of the others now. Held while the file is read or written, so that a
/// game's time is never written down while it is being let go of.
#[derive(Default)]
pub struct State {
    running: HashSet<Key>,
    telling: bool,
    /// Asked to tell while telling: a game ended meanwhile, and is told after.
    again: bool,
}

fn key(session: &Session) -> Key {
    (session.user.clone(), session.game, session.started)
}

/// A GOG game being played, whose time GOG is told of. Dropped without having ended
/// (it never ran, say), there is no time to tell.
pub struct Playing {
    session: Session,
    state: Arc<Mutex<State>>,
    /// Held for as long as the game runs, so that another app does not tell GOG of a
    /// time played that is not over.
    turn: Option<(PathBuf, Turn)>,
}

impl Playing {
    fn over(&mut self) {
        locked(&self.state).running.remove(&key(&self.session));
        if let Some((mark, turn)) = self.turn.take() {
            drop(turn);
            let _ = std::fs::remove_file(crumpet_fetch::turn::lock_of(&mark));
        }
    }
}

impl Drop for Playing {
    fn drop(&mut self) {
        self.over();
    }
}

/// What came of telling GOG.
#[derive(Default)]
pub struct Telling {
    /// The games whose time GOG now has (or will never take).
    pub games: HashSet<u64>,
    /// Why the rest waits for next time, where GOG did not answer.
    pub failed: Option<Error>,
}

fn locked(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(|e| e.into_inner())
}

fn sessions_file(player: &dyn Player) -> PathBuf {
    player.dirs().config.join("gog-sessions.json") // (not shown)
}

/// What the lock on a game being played is beside.
fn mark(player: &dyn Player, session: &Session) -> PathBuf {
    player.dirs().config.join(format!("gog-playing-{}-{}", session.game, session.started))
    // (not shown)
}

/// Who GOG is told of, where it is told at all.
fn told_of(player: &dyn Player) -> Option<String> {
    player.gog_user().filter(|_| player.tells_time())
}

/// Is another app still playing this one? (One whose app ended with the game running
/// left its mark behind, and no lock on it: the mark goes.)
fn played_elsewhere(player: &dyn Player, session: &Session) -> bool {
    let mark = mark(player, session);
    let lock = crumpet_fetch::turn::lock_of(&mark);
    if !lock.exists() {
        return false;
    }
    let free = Turn::now(&mark).is_some();
    if free {
        let _ = std::fs::remove_file(lock);
    }
    !free
}

impl GogPlay {
    /// A game is starting (`now`, in seconds since 1970): where it is a GOG game the
    /// account owns, and GOG is told, the time it is played from now on. (Only on
    /// Linux, the one system where GOG games are started from here.) A game the account
    /// does not own, installed under another, is not told: GOG would refuse it.
    pub fn starting(&self, player: &dyn Player, id: &str, now: u64) -> Option<Playing> {
        if !cfg!(target_os = "linux") {
            return None;
        }
        let game = gog_game(player, id)?;
        let session = Session { user: told_of(player)?, game, started: now, seconds: 0 };
        let mark = mark(player, &session);
        let turn = Turn::now(&mark).map(|turn| (mark, turn));
        locked(&self.time).running.insert(key(&session));
        Some(Playing { session, state: self.time.clone(), turn })
    }

    /// The game has run `seconds` more: written down, so that an app closed before the
    /// game still has it to tell. Once it has `ended`, [`GogPlay::tell_time`] is next.
    /// Where the person signed out of that account, or switched this off, meanwhile,
    /// nothing more is written down.
    pub fn played(&self, player: &dyn Player, playing: &mut Playing, seconds: u64, ended: bool) -> Result<()> {
        playing.session.seconds = playing.session.seconds.saturating_add(seconds);
        let kept = {
            let _state = locked(&self.time);
            let file = sessions_file(player);
            let _turn = Turn::wait(&file);
            // Asked while holding it: switching off and signing out let go of the file
            // holding it too, so that this is never written down after.
            match told_of(player).as_deref() == Some(playing.session.user.as_str()) {
                true => {
                    let mut waiting = gog_played::waiting(&file);
                    gog_played::note(&mut waiting, playing.session.clone());
                    gog_played::keep_waiting(&file, &waiting)
                }
                false => Ok(()),
            }
        };
        if ended {
            playing.over();
        }
        kept
    }

    /// Is there anything GOG may have to be told? (Quick, for the interface to ask.)
    pub fn time_waits(&self, player: &dyn Player) -> bool {
        told_of(player).is_some() && sessions_file(player).exists()
    }

    /// Tell GOG of the times played that are waiting, the account's own: one ask at a
    /// time; what GOG took, or will never take, is let go of, and the rest waits for
    /// next time. Asks over the network: never from the interface's thread.
    pub fn tell_time(&self, player: &dyn Player) -> Telling {
        let mut all = Telling::default();
        {
            let mut state = locked(&self.time);
            if state.telling {
                state.again = true;
                return all;
            }
            state.telling = true;
        }
        loop {
            // Another app telling GOG now tells it of these too; two at once would
            // tell it of each twice.
            if let Some(_turn) = Turn::now(&player.dirs().config.join("gog-telling")) {
                let once = self.tell_once(player);
                all.games.extend(once.games);
                all.failed = once.failed;
            }
            let mut state = locked(&self.time);
            // (After a failure, a game that ended meanwhile waits with the rest for next
            // time: asking again now would most likely fail too.)
            if !std::mem::take(&mut state.again) || all.failed.is_some() {
                state.telling = false;
                return all;
            }
        }
    }

    fn tell_once(&self, player: &dyn Player) -> Telling {
        let Some(user) = told_of(player) else { return Telling::default() };
        let file = sessions_file(player);
        let waiting: Vec<Session> = {
            let state = locked(&self.time);
            let _turn = Turn::wait(&file);
            gog_played::waiting(&file)
                .into_iter()
                .filter(|session| session.user == user && !state.running.contains(&key(session)))
                .filter(|session| !played_elsewhere(player, session))
                .collect()
        };
        if waiting.is_empty() {
            return Telling::default();
        }
        let (done, failed) = self.tell_each(player, &waiting);
        let _state = locked(&self.time);
        let _turn = Turn::wait(&file);
        // Signed out, or switched off, meanwhile: what was waiting is gone already, and
        // is not written down again.
        if told_of(player).as_deref() == Some(user.as_str()) && !done.is_empty() {
            let mut kept = gog_played::waiting(&file);
            kept.retain(|session| !done.contains(&key(session)));
            let _ = gog_played::keep_waiting(&file, &kept);
        }
        Telling { games: done.into_iter().map(|(_, game, _)| game).collect(), failed }
    }

    /// Tell GOG of each in turn, stopping at the first that fails (the next would most
    /// likely fail too). Says which are done with, and why it stopped.
    fn tell_each(&self, player: &dyn Player, waiting: &[Session]) -> (HashSet<Key>, Option<Error>) {
        // Only what will be sent needs GOG's key.
        if waiting.iter().all(|session| session.seconds < 60) {
            return (waiting.iter().map(key).collect(), None);
        }
        let mut done = HashSet::new();
        let access = match self.working(player, Duration::from_secs(30 * 60)) {
            Ok(working) => working.access,
            Err(e) => return (done, Some(e)),
        };
        let http = player.http();
        for session in waiting {
            // Signed out, or switched off, meanwhile: nothing more is told.
            if told_of(player).as_deref() != Some(session.user.as_str()) {
                return (done, None);
            }
            match gog_played::tell(http.as_ref(), &access, session) {
                Ok(Told::Taken | Told::Dropped) => {
                    done.insert(key(session));
                }
                Err(e) => return (done, Some(e)),
            }
        }
        (done, None)
    }

    /// Signed out of GOG, or GOG is no longer to be told: what was waiting to be told
    /// is let go of. (A game still running is not written down again: see
    /// [`GogPlay::played`].)
    pub fn forget_time(&self, player: &dyn Player) {
        let _state = locked(&self.time);
        let file = sessions_file(player);
        let _turn = Turn::wait(&file);
        let _ = gog_played::keep_waiting(&file, &[]);
    }
}
