//! What is kept of the person's accounts at other stores, and where those stores'
//! sign-in services are: the records and addresses that the settings file, the
//! catalog and the demo need. The signing in itself is `crumpet-fetch-accounts`.

use serde::{Deserialize, Serialize};

/// The sign-ins every Crumpet client shares, as the library file holds them. Where
/// the system has a keyring the three secrets are kept there and are empty here (see
/// `crumpet-fetch-accounts`' `secrets`); where it has none, the library file is the
/// private file they are kept in.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SignIns {
    /// Which entries in the keyring are this device's: made the first time one is kept.
    pub keys_id: String,
    /// Sign-ins the person signed out of while the keyring could not be told: still
    /// to be forgotten there.
    pub signed_out: Vec<String>,
    /// A GitHub token: a higher request allowance, and reports and recipes filed
    /// under the person's own name.
    pub github_token: String,
    /// The password of the person's own qBittorrent.
    pub qbittorrent_password: String,
    /// The key of the person's own Prowlarr or Jackett.
    pub indexers_key: String,
    /// The person's own SteamGridDB key: artwork for a game that has none.
    pub steamgriddb_key: String,
    /// The person's own IsThereAnyDeal key: every authorised store's price of a
    /// game, and the lowest it has been.
    pub itad_key: String,
}

impl SignIns {
    /// Whether nothing is kept at all (so the file need not say so).
    pub fn is_empty(&self) -> bool {
        *self == SignIns::default()
    }
}

/// A Steam account, as kept: its number and what it owns (see `steam_account`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SteamAccount {
    /// The account's number, as Steam writes it.
    pub steamid: String,
    /// Ids of what the account owns, sorted.
    pub owned: Vec<u32>,
    /// How long each was played and when last, where the sign-in learnt it: the
    /// game's id, minutes, and seconds since the Unix epoch. As of the sign-in, and
    /// kept apart from the account (see `steam_played`), not in the settings.
    #[serde(skip)]
    pub played: Vec<(u32, u64, u64)>,
    /// The ids on the account's wishlist, where the answer said (see `wishlist`);
    /// `None` where it did not. Taken into the favourites, never kept with the account.
    #[serde(skip)]
    pub wishlist: Option<Vec<u32>>,
}

impl SteamAccount {
    /// This answer, with what the account was known to own before kept as well. Steam's
    /// interface (asked with a Web API key) names the account's games only; the
    /// store's own list (from a sign-in) also names its add-ons, soundtracks and other
    /// things bought, which would otherwise stop showing as owned. Only for the same
    /// account. \[Seen with the maintainer's account: 2,991 on the store's list, 798
    /// games from the interface.\]
    pub fn keeping_what_was_owned(mut self, before: Option<&SteamAccount>) -> SteamAccount {
        if let Some(before) = before.filter(|before| before.steamid == self.steamid) {
            self.owned.extend_from_slice(&before.owned);
            self.owned.sort_unstable();
            self.owned.dedup();
        }
        self
    }

    pub fn owns(&self, app: u32) -> bool {
        self.owned.binary_search(&app).is_ok()
    }

    /// Does the account own this app? `key` is the app's id at Steam.
    pub fn owns_key(&self, key: &str) -> bool {
        key.parse().is_ok_and(|app| self.owns(app))
    }
}

/// A GOG account, as kept: its number and what it owns (see `gog_account`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct GogAccount {
    /// The account's number, as GOG writes it.
    pub user: String,
    /// Ids of what the account owns, sorted.
    pub owned: Vec<u64>,
}

impl GogAccount {
    /// Does the account own this game? `key` is the game's id at GOG.
    pub fn owns_key(&self, key: &str) -> bool {
        key.parse::<u64>().is_ok_and(|id| self.owned.binary_search(&id).is_ok())
    }
}

/// An Epic account, as kept: the name it shows and what it owns (see `epic_account`).
/// Nothing here can act as the account.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct EpicAccount {
    pub name: String,
    pub owned: Vec<EpicGame>,
}

impl EpicAccount {
    /// Does the account own this game? `key` is its namespace, as in `epic:<key>`.
    pub fn owns_key(&self, key: &str) -> bool {
        self.owned.iter().any(|game| game.namespace == key)
    }
}

/// A game an Epic account owns.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct EpicGame {
    /// What Epic downloads and starts it by ("Sugar"). Not what its shop knows it by.
    pub app: String,
    /// What its shop knows it by: the key of its page here.
    pub namespace: String,
    pub title: String,
    /// One of Epic's own pictures, wide; empty with none.
    pub picture: String,
    /// The build Epic has now for each system it has one for.
    pub windows: Option<String>,
    pub mac: Option<String>,
    /// The launcher of another company it is installed by ("The EA App"), where it is:
    /// Epic then has nothing to download.
    pub through: String,
}

/// The name of an Epic download on a game's page, which is not an address: only a name,
/// read back by installing (`epic-game://Sugar/windows`).
pub fn epic_download(app: &str, os: &str) -> String {
    format!("epic-game://{app}/{os}")
}

/// What is to be fetched, and for which system, from that name.
pub fn epic_parts(name: &str) -> Option<(&str, &str)> {
    let (app, os) = name.strip_prefix("epic-game://")?.split_once('/')?;
    (epic_app_ok(app) && matches!(os, "windows" | "mac")).then_some((app, os))
}

/// A name Epic could have given a download: it becomes a folder's name and a word on a
/// command line, so nothing that means something in either.
pub fn epic_app_ok(app: &str) -> bool {
    (1..=100).contains(&app.len())
        && !app.starts_with(['-', '.'])
        && app.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// Steam's own interface for signing in with a QR code, and for what an account owns.
pub mod steam {
    pub const BEGIN_URL: &str = "https://api.steampowered.com/IAuthenticationService/BeginAuthSessionViaQR/v1/";
    pub const POLL_URL: &str = "https://api.steampowered.com/IAuthenticationService/PollAuthSessionStatus/v1/";
    pub const OWNED_URL: &str = "https://api.steampowered.com/IPlayerService/GetOwnedGames/v1/";
}

/// GOG's sign-in service, and where it says what an account owns.
pub mod gog {
    pub const TOKEN_URL: &str = "https://auth.gog.com/token";
    pub const OWNED_URL: &str = "https://embed.gog.com/user/data/games";
}

/// GitHub's sign-in for a device without a keyboard.
pub mod github {
    pub const CODE_URL: &str = "https://github.com/login/device/code";
    pub const TOKEN_URL: &str = "https://github.com/login/oauth/access_token";
}

/// An Amazon account, as kept: the name it shows and the games it owns in Amazon Games
/// (see `amazon_account`). Nothing here can act as the account.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AmazonAccount {
    pub name: String,
    pub owned: Vec<AmazonGame>,
}

impl AmazonAccount {
    /// Does the account own this game? `key` as in `amazon:<key>`.
    pub fn owns_key(&self, key: &str) -> bool {
        self.owned.iter().any(|game| game.key == key)
    }
}

/// A game an Amazon account owns. Amazon has no list of its games that can be read without
/// an account, so what is said here is all its page here has to go by.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AmazonGame {
    /// The end of what Amazon calls it (see [`AMAZON_PRODUCT`]): the key of its page here.
    pub key: String,
    pub title: String,
    pub about: String,
    pub maker: String,
    pub genres: Vec<String>,
    /// The day it came out, as `2019-03-04`; empty where it is not said.
    pub released: String,
    /// Pictures at Amazon: a square one, a wide one, and some of the game itself.
    pub icon: String,
    pub wide: String,
    pub pictures: Vec<String>,
    /// What the boards whose word Amazon passes on say: the ESRB, PEGI and the USK.
    pub ratings: Vec<crate::parental::Rating>,
}

/// What every one of Amazon's own names for a game begins with.
pub const AMAZON_PRODUCT: &str = "amzn1.adg.product."; // (not shown)

/// The name of an Amazon download on a game's page, which is not an address: only a name,
/// read back by installing.
pub fn amazon_download(key: &str) -> String {
    format!("amazon-game://{key}/windows")
}

/// Which game is to be fetched, from that name.
pub fn amazon_key_in(name: &str) -> Option<&str> {
    name.strip_prefix("amazon-game://")?.strip_suffix("/windows").filter(|key| amazon_key_ok(key))
}

/// The end of a name Amazon could have given a game: it becomes a file's name and part of
/// a word on a command line.
pub fn amazon_key_ok(key: &str) -> bool {
    (1..=64).contains(&key.len())
        && !key.starts_with('-')
        && key.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// itch.io's interface for other programs, as it documents it (itch.io/docs/api), and the
/// page a person signs in on.
pub mod itch {
    pub const AUTHORIZE_URL: &str = "https://itch.io/user/oauth"; // (not shown)
    pub const API: &str = "https://api.itch.io"; // (not shown)
}

/// An itch.io account, as kept: the name it shows and what it owns (see `itch_account`).
/// Nothing here can act as the account.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ItchAccount {
    pub name: String,
    pub owned: Vec<ItchGame>,
}

impl ItchAccount {
    /// Does the account own this? `key` as in `itch:<key>`.
    pub fn owns_key(&self, key: &str) -> bool {
        self.owned.iter().any(|game| game.key.eq_ignore_ascii_case(key))
    }
}

/// Something an itch.io account owns: bought, or claimed in a bundle. itch.io sells more
/// than games (tools, drawings, books), and says which it is.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ItchGame {
    /// The key of its page here: `<maker>/<game>`.
    pub key: String,
    /// itch.io's own number for it, and for the account's ownership of it.
    pub id: u64,
    pub download_key: u64,
    pub title: String,
    pub about: String,
    pub maker: String,
    pub cover: String,
    /// "game", "tool", "assets", "book" ... in itch.io's words.
    pub kind: String,
    /// The day it was published, as `2019-03-04`; empty where it is not said.
    pub released: String,
    /// The systems its maker marked it for.
    pub systems: ItchSystems,
}

impl ItchGame {
    pub fn is_game(&self) -> bool {
        // (What says nothing is a game: nearly everything there is.)
        matches!(self.kind.as_str(), "" | "game")
    }
}

/// What a maker ticked on itch.io for a game or for one of its files.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ItchSystems {
    pub windows: bool,
    pub mac: bool,
    pub linux: bool,
    pub android: bool,
}

impl ItchSystems {
    pub fn list(self) -> Vec<crate::platform::Os> {
        use crate::platform::Os;
        let each =
            [(self.windows, Os::Windows), (self.mac, Os::MacOs), (self.linux, Os::Linux), (self.android, Os::Android)];
        each.into_iter().filter_map(|(on, os)| on.then_some(os)).collect()
    }
}

/// One file of a game on itch.io, as its interface lists it for a person who is signed in.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ItchUpload {
    pub id: u64,
    /// The file's name, as its maker called it: not to be used as a path.
    pub file: String,
    pub size: u64,
    pub systems: ItchSystems,
    /// Part of the game, to try it by.
    pub demo: bool,
    /// The version its maker gave the build, or itch.io's number for the build, and the day it
    /// was put up; for a file put up by hand, which has neither, the day alone (see
    /// `version::of_upload`).
    pub version: String,
    /// The day it was put up, as `2019-03-04`.
    pub published: String,
}

/// Whoever is signed in to itch.io, as far as finding needs them: the list of a game's
/// files, which itch.io gives to nobody who has not signed in. The token stays with whoever
/// made this (`itch_account::Files` of the accounts crate).
pub trait ItchFiles: Send + Sync {
    /// The files of the game with this number. `download_key` for one the account owns.
    fn files(&self, game: u64, download_key: Option<u64>) -> crate::error::Result<Vec<ItchUpload>>;
}

/// What a download from itch.io is: which file of which game, for which system, and by what
/// right.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItchDownload {
    pub game: u64,
    pub upload: u64,
    /// 0 for a game that costs nothing, which needs none.
    pub download_key: u64,
    pub os: crate::platform::Os,
}

const ITCH_DOWNLOAD: &str = "itch-upload://"; // (not shown)

impl ItchDownload {
    /// Its name on a game's page, which is not an address: only a name, read back by
    /// installing.
    pub fn name(&self) -> String {
        format!("{ITCH_DOWNLOAD}{}/{}/{}/{}", self.game, self.upload, self.download_key, self.os.key())
    }

    /// Read that name.
    pub fn read(name: &str) -> Option<ItchDownload> {
        use crate::platform::Os;
        let mut parts = name.strip_prefix(ITCH_DOWNLOAD)?.split('/');
        let mut number = || {
            let part = parts.next().filter(|part| part.chars().all(|c| c.is_ascii_digit()))?;
            part.parse::<u64>().ok()
        };
        let (game, upload, download_key) = (number()?, number()?, number()?);
        let word = parts.next()?;
        let os = [Os::Windows, Os::Linux, Os::MacOs, Os::Android].into_iter().find(|os| os.key() == word)?;
        (parts.next().is_none() && game > 0 && upload > 0).then_some(ItchDownload { game, upload, download_key, os })
    }
}

/// `<maker>/<game>`: the first is the name of a place on the internet, the second a folder
/// in it, and both become the name of a folder on the disk.
pub fn itch_key_ok(key: &str) -> bool {
    let plain = |part: &str, most: usize| {
        (1..=most).contains(&part.len())
            && !part.starts_with('-')
            && part.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
    };
    key.split_once('/').is_some_and(|(maker, game)| {
        plain(maker, 63) && !maker.chars().any(|c| c.is_ascii_uppercase()) && plain(game, 150)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_itch_download_is_numbers_and_a_system_and_nothing_else() {
        let one = ItchDownload { game: 7, upload: 81, download_key: 0, os: crate::platform::Os::Linux };
        assert_eq!(ItchDownload::read(&one.name()), Some(one));
        for no in [
            "itch-upload://7/81/0/plan9",
            "itch-upload://7/81/linux",
            "itch-upload://7/../0/linux",
            "itch-upload://7/+81/0/linux",
            "itch-upload://0/81/0/linux",
            "itch-upload://7/81/0/linux/x",
            "https://7/81/0/linux",
        ] {
            assert_eq!(ItchDownload::read(no), None, "{no}");
        }
        for (key, ok) in [
            ("glasswing/tidewater-2", true),
            ("glass_wing/Tide_Water", true),
            ("glasswing", false),
            ("Glasswing/tide", false),
            ("glasswing/..", false),
            ("glass.wing/tide", false),
            ("glasswing/a/b", false),
            ("-x/tide", false),
        ] {
            assert_eq!(itch_key_ok(key), ok, "{key}");
        }
    }

    #[test]
    fn an_amazon_download_is_a_plain_name_and_nothing_else() {
        let key = "0a1b2c3d-0000-4000-8000-00000000000f";
        assert_eq!(amazon_key_in(&amazon_download(key)), Some(key));
        for no in [
            "amazon-game:///windows",
            "amazon-game://../x/windows",
            "amazon-game://--help/windows",
            "amazon-game://a",
            "epic-game://a/windows",
        ] {
            assert_eq!(amazon_key_in(no), None, "{no}");
        }
    }

    #[test]
    fn an_epic_download_is_a_plain_name_and_nothing_else() {
        assert_eq!(epic_parts(&epic_download("Sugar", "windows")), Some(("Sugar", "windows")));
        for no in [
            "epic-game://../x/windows",
            "epic-game://--help/windows",
            "epic-game://.legendary/mac",
            "epic-game://a b/windows",
            "epic-game:///windows",
            "epic-game://Sugar/linux",
            "https://Sugar/windows",
        ] {
            assert_eq!(epic_parts(no), None, "{no}");
        }
    }
}
