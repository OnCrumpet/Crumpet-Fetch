//! A game's saves on this device and in GOG's cloud: finding the game's folders, its
//! client at GOG and the key for its saves, and bringing the two into step. What is
//! moved, and when, is decided in `gog_saves`.
//!
//! \[Tried for real on 2026-12-06 with a real account, in Crumpet Market, for Tyrian
//! 2000: looked at, one file sent, removed here, brought back the same.\]

use super::{GogPlay, Player};
use crate::gog_saves::{self, Agreed, Client, Cloud, Keep, Setup, Synced};
use crate::install;
use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::http::Http;
use crumpet_fetch::model::{AppId, SourceKind};
use crumpet_fetch::told::{Account, Action, Told};
use crumpet_fetch::turn::Turn;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// How a game's saves stand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Saves {
    /// The same here and in the cloud, this many files.
    InStep { files: usize },
    /// Changed since they were last in step, and nothing moved yet: here, in the
    /// cloud, or some files on each side.
    Waiting { here: bool, there: bool },
    /// The same files changed on both sides: the person chooses which to keep. (Also
    /// after a game ended, whatever else was sent then.)
    Differ,
    /// Brought into step now: files sent and fetched, and whether what was replaced
    /// was put aside on this device first.
    Moved { sent: usize, fetched: usize, kept_aside: bool },
}

/// A game's client at GOG, and its save folders here by GOG's names for them.
type Places = (Client, Vec<(String, PathBuf)>);

/// The GOG game an id names, where the person owns it and it is set up here to run
/// through Proton (GOG keeps no saves for games' Linux versions).
pub fn game_through_proton(player: &dyn Player, id: &str) -> Option<u64> {
    let game = gog_game(player, id)?;
    let folder = game_folder(player, game);
    gog_saves::install_folder(&folder.join("prefix"), game).map(|_| game)
}

/// The GOG game an id names, where the person owns it.
pub(super) fn gog_game(player: &dyn Player, id: &str) -> Option<u64> {
    let app = AppId::parse(id).filter(|app| app.source == SourceKind::Gog)?;
    app.key.parse().ok().filter(|game| player.owns_gog(*game))
}

/// Where it is kept what a game's saves here and in GOG's cloud last agreed on: in the
/// game's own folder, beside its Windows, so that it goes when the game is removed. It
/// speaks of the saves in that Windows. Kept longer, it would say of a game installed
/// again that its saves are missing here by choice, and they would not be fetched.
///
/// Earlier versions kept it in `before`, in the settings folder. That is taken over
/// where it speaks of this very Windows, which was then there when it was last written;
/// else the game was installed again since, and nothing is agreed yet. (Nor where the
/// disk does not say when a folder was made: at worst the person is asked once.)
fn agreed_in(folder: &Path, before: &Path) -> PathBuf {
    let agreed = folder.join("saves-agreed.json"); // (not shown)
    if before.is_file() {
        let made = std::fs::metadata(folder.join("prefix")).and_then(|meta| meta.created());
        let written = std::fs::metadata(before).and_then(|meta| meta.modified());
        let of_this = matches!((made, written), (Ok(made), Ok(written)) if made <= written);
        if !of_this || agreed.exists() || std::fs::copy(before, &agreed).is_ok() {
            let _ = std::fs::remove_file(before);
        }
    }
    agreed
}

/// The same for the account that is signed in: a file of its own, since another account's
/// cloud holds other saves, and what was agreed with one says nothing of the other. One
/// that does not say whose it is (as it was kept before) is this account's where the
/// account's cloud still holds something of it; else it waits for the account whose it is.
fn agreed_with(http: &dyn Http, cloud: &Cloud, folder: &Path, before: &Path) -> Result<PathBuf> {
    let own = folder.join(format!("saves-agreed-{}.json", cloud.user)); // (not shown)
    let unnamed = agreed_in(folder, before);
    if !own.exists() && unnamed.is_file() && gog_saves::is_of(http, cloud, &Agreed::read(&unnamed))? {
        std::fs::rename(&unnamed, &own)?;
    }
    Ok(own)
}

/// The folder a GOG game is set up in to run through Proton.
fn game_folder(player: &dyn Player, game: u64) -> PathBuf {
    crate::winrun::folder_for(player.dirs(), &install::gog::name_of(game, "windows"))
}

/// Where what GOG says of games is kept, one file for each game.
fn noted_in(player: &dyn Player) -> PathBuf {
    player.dirs().cache.join("gog-saves") // (not shown)
}

fn noted(player: &dyn Player, game: u64) -> Option<Setup> {
    let file = noted_in(player).join(format!("{game}.json"));
    std::fs::read_to_string(file).ok().and_then(|text| serde_json::from_str(&text).ok())
}

impl GogPlay {
    /// Do something with a game's saves while nobody else does, in this app or another:
    /// before it starts, after it ends, and the person's own choice could otherwise
    /// each write what both sides agreed; and each unpacks the same file to learn of
    /// the game.
    fn alone<T>(&self, player: &dyn Player, game: u64, work: impl FnOnce() -> T) -> T {
        let lock = self.saves.lock().unwrap().entry(game).or_default().clone();
        let _here = lock.lock().unwrap_or_else(|e| e.into_inner());
        let folder = noted_in(player);
        let _ = std::fs::create_dir_all(&folder);
        let _everywhere = Turn::wait(&folder.join(format!("{game}.json")));
        work()
    }

    /// The game's save folders on this device, by GOG's names for them: `None` where
    /// the game has no cloud saves, or is not set up here through Proton.
    fn places(&self, player: &dyn Player, game: u64) -> Result<Option<Places>> {
        let prefix = game_folder(player, game).join("prefix");
        let Some(installed) = gog_saves::install_folder(&prefix, game) else { return Ok(None) };
        let setup = match noted(player, game) {
            Some(setup) => setup,
            None => {
                let http = player.http();
                let client = gog_saves::client_of(http.as_ref(), &noted_in(player), game)?;
                let locations = match &client {
                    Some(client) => gog_saves::locations(http.as_ref(), client)?,
                    None => None,
                };
                let setup = Setup { client, locations };
                if let Ok(text) = serde_json::to_string(&setup) {
                    let _ = std::fs::write(noted_in(player).join(format!("{game}.json")), text);
                }
                setup
            }
        };
        let (Some(client), Some(locations)) = (setup.client, setup.locations) else { return Ok(None) };
        let user = gog_saves::windows_user(&prefix);
        let places: Vec<(String, PathBuf)> = locations
            .iter()
            .filter_map(|location| {
                Some((location.name.clone(), gog_saves::resolve(&location.path, &installed, &user)?))
            })
            .collect();
        Ok((!places.is_empty()).then_some((client, places)))
    }

    /// The key for one game's saves, asked for with the person's lasting GOG key.
    fn saves_key(&self, player: &dyn Player, client: &Client) -> Result<Cloud> {
        let http = player.http();
        let key =
            self.keys.with_lasting(player.keeper(), |lasting| gog_saves::game_key(http.as_ref(), client, lasting))?;
        let (access, user) = key.ok_or_else(|| {
            Error::from(
                Told::new("Sign in to GOG to keep your saves in GOG's cloud.").action(Action::SignIn(Account::Gog)),
            )
        })?;
        Ok(Cloud { access, user, client: client.clone() })
    }

    /// Look at, or bring into step, a game's saves on this device and in GOG's cloud
    /// (`keep` is `None` to look only). Nothing where the game has no cloud saves.
    pub fn saves(&self, player: &dyn Player, game: u64, keep: Option<Keep>) -> Result<Option<Saves>> {
        self.alone(player, game, || {
            let Some((client, places)) = self.places(player, game)? else { return Ok(None) };
            let cloud = self.saves_key(player, &client)?;
            let http = player.http();
            // The copies put aside, and what both sides last held.
            let folder = player.dirs().config.join("cloud-saves").join(game.to_string()); // (not shown)
            let before = folder.join("agreed.json"); // (not shown)
            let agreed = agreed_with(http.as_ref(), &cloud, &game_folder(player, game), &before)?;
            let Some(keep) = keep else {
                let looked = gog_saves::look(http.as_ref(), &cloud, &places, &agreed)?;
                let changes = &looked.changes;
                let (here, there) = (!changes.here.is_empty(), !changes.there.is_empty());
                return Ok(Some(match (changes.both.is_empty(), here || there) {
                    (false, _) => Saves::Differ,
                    (true, true) => Saves::Waiting { here, there },
                    (true, false) => Saves::InStep { files: looked.on_both },
                }));
            };
            let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_secs());
            let now = gog_saves::utc_time(now);
            let synced = gog_saves::sync(http.as_ref(), &cloud, &places, &agreed, &folder.join("aside"), keep, &now)?;
            Ok(Some(match synced {
                Synced::BothChanged { .. } => Saves::Differ,
                Synced::Moved { sent, fetched, kept_aside } => {
                    Saves::Moved { sent, fetched, kept_aside: kept_aside.is_some() }
                }
            }))
        })
    }

    /// A game's own client (`None` for a game GOG lists no build for Windows of, which
    /// is where GOG names it): learnt once a session, from what its cloud saves noted
    /// where they did, else from GOG.
    pub fn client_of(&self, player: &dyn Player, game: u64) -> Result<Option<Client>> {
        if let Some(known) = self.clients.lock().unwrap().get(&game).cloned() {
            return Ok(known);
        }
        let client = self.alone(player, game, || match noted(player, game) {
            Some(setup) => Ok(setup.client),
            None => gog_saves::client_of(player.http().as_ref(), &noted_in(player), game),
        })?;
        self.clients.lock().unwrap().insert(game, client.clone());
        Ok(client)
    }

    /// A key for one GOG game (for its achievements), and the account's number: kept
    /// for most of the hour GOG's keys last, for the sign-in it was had with, so that
    /// opening game after game does not ask GOG each time.
    pub fn game_access(&self, player: &dyn Player, client: &Client, sign_in: u64) -> Result<(String, String)> {
        const FOR: Duration = Duration::from_secs(45 * 60);
        if let Some((access, user, had, of)) = self.game_keys.lock().unwrap().get(&client.id) {
            if *of == sign_in && had.elapsed() < FOR {
                return Ok((access.clone(), user.clone()));
            }
        }
        let cloud = self.saves_key(player, client)?;
        self.game_keys
            .lock()
            .unwrap()
            .insert(client.id.clone(), (cloud.access.clone(), cloud.user.clone(), Instant::now(), sign_in));
        Ok((cloud.access, cloud.user))
    }
}
