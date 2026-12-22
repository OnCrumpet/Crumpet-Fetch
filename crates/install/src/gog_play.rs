//! What goes with playing a GOG game, besides starting it: its saves brought from
//! GOG's cloud before and sent after ([`saves`]), what it records reaching the
//! person's GOG account ([`comet`]), and GOG told how long it was played ([`time`]).
//!
//! The parts are each in a module of their own (`gog_saves`, `galaxy`,
//! `crumpet_fetch_accounts::gog_played`); here is what decides when each is used, and
//! what is remembered between uses. An app keeps one [`GogPlay`] for as long as it is
//! open, and says how things went in its own words.
//!
//! Crumpet's apps share one settings folder and may be open at once: whatever is kept
//! there is changed by one of them at a time.

use crate::gog_saves::Client;
use crumpet_fetch::dirs::Dirs;
use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::http::Http;
use crumpet_fetch::told::{Account, Action, Told};
use crumpet_fetch_accounts::gog_keys::{GogKeys, Working};
use crumpet_fetch_accounts::secrets::Keeper;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub mod comet;
pub mod saves;
pub mod time;

/// What an app knows of whoever is playing: asked each time it matters, as the person
/// may sign out or change a setting while a game runs.
pub trait Player {
    fn dirs(&self) -> &Dirs;
    fn http(&self) -> Arc<dyn Http>;
    fn keeper(&self) -> &Keeper;
    /// The number of the GOG account signed in to, if one is.
    fn gog_user(&self) -> Option<String>;
    /// Does that account own the game (GOG's number for it)?
    fn owns_gog(&self, game: u64) -> bool;
    /// May GOG be told how long games are played?
    fn tells_time(&self) -> bool;
    /// May Comet stand in for GOG Galaxy while games run?
    fn uses_comet(&self) -> bool;
}

/// A key for one game: the key, the account's number, when it was had and for which
/// sign-in.
type GameKey = (String, String, Instant, u64);

/// One app's side of playing GOG games.
pub struct GogPlay {
    pub keys: GogKeys,
    /// Games' own clients, as learnt this session (`None` for a game GOG lists no
    /// build of), by GOG's number for the game.
    clients: Mutex<HashMap<u64, Option<Client>>>,
    /// Keys for games, by the game's client.
    game_keys: Mutex<HashMap<String, GameKey>>,
    /// One use of a game's saves at a time.
    saves: Mutex<HashMap<u64, Arc<Mutex<()>>>>,
    comet: Mutex<comet::State>,
    time: Arc<Mutex<time::State>>,
}

impl GogPlay {
    pub fn new(dirs: &Dirs) -> GogPlay {
        GogPlay {
            keys: GogKeys::new(&dirs.config),
            clients: Mutex::default(),
            game_keys: Mutex::default(),
            saves: Mutex::default(),
            comet: Mutex::default(),
            time: Arc::default(),
        }
    }

    /// The person signed out of GOG: Comet, which holds the account's keys, stops now,
    /// and what was waiting to be told to GOG is let go of.
    pub fn signed_out(&self, player: &dyn Player) {
        self.keys.changed();
        self.game_keys.lock().unwrap().clear();
        self.comet_signed_out();
        self.forget_time(player);
    }

    /// GOG's working key for the account (see [`GogKeys::working`]).
    pub fn working(&self, player: &dyn Player, no_older_than: Duration) -> Result<Working> {
        self.keys.working(player.http().as_ref(), player.keeper(), no_older_than)
    }
}

/// GOG is not signed in to, and what was asked for needs it.
fn sign_in_first() -> Error {
    Told::new("Sign in to GOG first.").action(Action::SignIn(Account::Gog)).into()
}

#[cfg(test)]
mod tests;
