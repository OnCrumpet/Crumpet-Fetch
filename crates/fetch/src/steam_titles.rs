//! The names of what a Steam account owns.
//!
//! Signing in tells an app which games an account owns, as numbers. Steam's store gives
//! the name, pictures and kind of many at once, to anyone, with no key: so the person's
//! sign-in is not used for this at all. It also names games no longer sold (which their
//! owners can still play), and says which numbers are extra content, soundtracks and
//! the like. What was learnt is kept in the cache folder, each number asked about once.
//!
//! [Asked of api.steampowered.com on 2026-12-22: two hundred in one address were
//! answered in a quarter of a second, and three hundred refused (414, too long). Of two
//! games no longer sold, Skyrim's first edition and Grand Theft Auto III, both were
//! named, with their pictures. A number it says nothing of comes back as 0.]

use crate::http::{url_encode, Http};
use crate::owned_names::Named;
use crate::source::steam::Assets;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// How many games one request asks about: a good deal below what makes the address too
/// long, as newer games have longer numbers.
const AT_A_TIME: usize = 100;

const GET_ITEMS: &str = "https://api.steampowered.com/IStoreBrowseService/GetItems/v1";

/// One thing an account owns, as much of it as a library needs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Title {
    pub id: u64,
    /// Empty where Steam had nothing to say of the number.
    #[serde(default)]
    pub title: String,
    /// A game, a program, or something else (extra content, a soundtrack, a video).
    #[serde(default)]
    pub kind: Kind,
    /// Its small square icon (32 by 32), as Steam's own library lists it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub icon: String,
    /// Its tall cover; empty where Steam names none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub cover: String,
    #[serde(default)]
    pub players: Players,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Game,
    Program,
    #[default]
    Other,
}

/// Who can play a game, as its makers say at Steam. Nothing set: they do not say.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Players {
    /// One person, by themselves.
    pub alone: bool,
    /// With or against others, however they are joined.
    pub others: bool,
    /// Others on the same side.
    pub together: bool,
    /// Others on the same screen.
    pub same_screen: bool,
}

impl Players {
    /// From Steam's numbers for it, each named as its store pages name it. [Read from
    /// its store's `appdetails` on 2026-12-22.]
    pub(crate) fn from(said: &[u32]) -> Players {
        let any = |these: &[u32]| said.iter().any(|one| these.contains(one));
        let single_player = [2];
        // Multi-player, MMO, Cross-Platform Multiplayer, and the PvP kinds: any, online,
        // LAN.
        let others = [1, 20, 27, 49, 36, 47];
        // Co-op: any, online, LAN.
        let co_op = [9, 38, 48];
        // Shared/Split Screen: any, PvP.
        let shared_screen = [24, 37];
        let shared_co_op = [39];
        let (together, same_screen) = (any(&co_op) || any(&shared_co_op), any(&shared_screen) || any(&shared_co_op));
        Players { alone: any(&single_player), others: any(&others) || together || same_screen, together, same_screen }
    }
}

impl Title {
    /// Something to install and play by itself.
    pub fn is_a_game(&self) -> bool {
        !self.title.is_empty() && self.kind == Kind::Game
    }
}

impl Named for Title {
    fn unknown(id: u64) -> Title {
        Title {
            id,
            title: String::new(),
            kind: Kind::Other,
            icon: String::new(),
            cover: String::new(),
            players: Players::default(),
        }
    }
    fn id(&self) -> u64 {
        self.id
    }
    fn name(&self) -> &str {
        &self.title
    }
}

fn url(ids: &[u64]) -> String {
    let wanted: Vec<String> = ids.iter().map(|id| format!("{{\"appid\":{id}}}")).collect();
    // (In English, as the rest of the catalog names games; the country is asked for and
    // changes neither names nor pictures.)
    let input = format!(
        "{{\"ids\":[{}],\"context\":{{\"language\":\"english\",\"country_code\":\"US\"}},\"data_request\":{{\"include_assets\":true}}}}",
        wanted.join(",")
    );
    format!("{GET_ITEMS}?input_json={}", url_encode(&input))
}

/// What one answer says of those asked about. Nothing where it is not Steam's answer at
/// all (a sign-in page of the network's own, say): that says nothing of what it knows.
fn read(answer: &str, asked: &[u64]) -> Option<Vec<Title>> {
    #[derive(Deserialize)]
    struct Answer {
        response: Items,
    }
    #[derive(Deserialize)]
    struct Items {
        #[serde(deserialize_with = "crate::source::each")]
        store_items: Vec<Item>,
    }
    #[derive(Deserialize, Default)]
    #[serde(default)]
    struct Item {
        appid: u64,
        name: String,
        #[serde(rename = "type")]
        kind: Option<u32>,
        assets: Option<Assets>,
        categories: Categories,
    }
    #[derive(Deserialize, Default)]
    #[serde(default)]
    struct Categories {
        supported_player_categoryids: Vec<u32>,
    }
    let items = serde_json::from_str::<Answer>(answer).ok()?.response.store_items;
    let titles = items.into_iter().filter(|item| asked.contains(&item.appid)).map(|item| {
        let assets = item.assets.unwrap_or_default();
        Title {
            id: item.appid,
            title: item.name.trim().chars().take(200).collect(),
            kind: match item.kind {
                Some(0) => Kind::Game,
                Some(6) => Kind::Program,
                _ => Kind::Other,
            },
            icon: assets.icon(item.appid).unwrap_or_default(),
            cover: assets.library().poster.unwrap_or_default(),
            players: Players::from(&item.categories.supported_player_categoryids),
        }
    });
    Some(titles.collect())
}

/// What is known of each thing the account owns, in the order of their names: read from
/// `kept` (a file in the cache folder), and Steam asked about the rest for as long as
/// `going` says to.
pub fn of(http: &dyn Http, kept: &Path, owned: &[u32], going: &dyn Fn() -> bool) -> Vec<Title> {
    let owned: Vec<u64> = owned.iter().map(|id| u64::from(*id)).collect();
    let ask = |some: &[u64]| http.get(&url(some)).ok().and_then(|answer| read(&answer, some));
    crate::owned_names::of(kept, &owned, AT_A_TIME, going, &ask)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::{Error, Result};
    use std::sync::Mutex;

    /// Steam's answers on 2026-12-22, cut down to what is read.
    const ANSWER: &str = r#"{"response":{"store_items":[
        {"id":72850,"success":1,"visible":true,"name":"The Elder Scrolls V: Skyrim","appid":72850,"type":0,"unlisted":true,
         "categories":{"supported_player_categoryids":[2]},
         "assets":{"asset_url_format":"steam/apps/72850/${FILENAME}?t=1788199504","library_capsule":"library_600x900.jpg",
                   "community_icon":"b9aca8a189abd8d6aaf09047dbb0f57582683e1c"}},
        {"id":435870,"success":1,"visible":true,"name":"Fallout 4 - Automatron","appid":435870,"type":4,
         "assets":{"asset_url_format":"steam/apps/435870/${FILENAME}?t=1533677288"}},
        {"id":431960,"success":1,"visible":true,"name":"Wallpaper Engine","appid":431960,"type":6},
        {"id":620,"success":1,"visible":true,"name":"Portal 2","appid":620,"type":0,
         "categories":{"supported_player_categoryids":[2,1,9,38,39,24]},
         "assets":{"asset_url_format":"steam/apps/620/${FILENAME}","community_icon":"../../elsewhere"}},
        {"item_type":0,"id":0,"success":15,"visible":false},
        {"id":999,"success":1,"name":"Not asked for","appid":999,"type":0}]}}"#;

    struct Steam(Mutex<Vec<String>>, &'static str);
    impl Http for Steam {
        fn get(&self, url: &str) -> Result<String> {
            self.0.lock().unwrap().push(crate::demo::url_decode(url));
            Ok(self.1.to_string())
        }
        fn download(&self, url: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
            Err(Error::NotFound(url.to_string()))
        }
    }

    #[test]
    fn what_a_steam_account_owns_is_named_also_what_is_no_longer_sold() {
        let folder = std::env::temp_dir().join(format!("crumpet-steam-titles-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let kept = folder.join("steam-owned.json");
        let owned = [480, 620, 72850, 431960, 435870];
        // The network's own sign-in page is not Steam saying it knows none of them.
        let garbled = Steam(Mutex::default(), "<html>Sign in to this network</html>");
        assert!(of(&garbled, &kept, &owned, &|| true).is_empty());
        let steam = Steam(Mutex::default(), ANSWER);
        let titles = of(&steam, &kept, &owned, &|| true);
        assert_eq!(titles.len(), 5, "and one it says nothing of, so that it is not asked again");
        let games: Vec<&Title> = titles.iter().filter(|title| title.is_a_game()).collect();
        assert_eq!(
            games.iter().map(|game| game.title.as_str()).collect::<Vec<_>>(),
            ["Portal 2", "The Elder Scrolls V: Skyrim"]
        );
        assert_eq!(
            games[1].icon,
            "https://shared.akamai.steamstatic.com/community_assets/images/apps/72850/b9aca8a189abd8d6aaf09047dbb0f57582683e1c.jpg"
        );
        assert!(games[1].cover.ends_with("/store_item_assets/steam/apps/72850/library_600x900.jpg?t=1788199504"));
        assert_eq!((games[0].icon.as_str(), games[0].cover.as_str()), ("", ""), "no address of its own making");
        assert_eq!(games[0].players, Players { alone: true, others: true, together: true, same_screen: true });
        assert_eq!(games[1].players, Players { alone: true, ..Players::default() });
        // Kept: nothing is asked a second time.
        assert_eq!(of(&steam, &kept, &owned, &|| true), titles);
        let asked = steam.0.lock().unwrap();
        assert_eq!(asked.len(), 1);
        assert!(asked[0].contains(r#"{"appid":72850}"#) && !asked[0].contains("999"));
        let _ = std::fs::remove_dir_all(&folder);
    }
}
