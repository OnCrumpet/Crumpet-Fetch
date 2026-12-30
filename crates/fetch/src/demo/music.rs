//! Made-up artists, albums and songs, at the real music services: what the demo has of
//! [`crate::music`]. None of them exist. They are answered in the shapes of the published
//! list, Wikidata, Wikimedia Commons, Wikipedia and the Jellyfin server of the demo's own
//! ([`super::watch::SERVER`]).

use super::{encode_png, url_decode};
use crate::http::Changed;
use crate::music::{Id, PUBLISHED};
use serde_json::{json, Value};

/// The day the list is of.
const DAY: &str = "2026-12-29";

/// Name, name in Latin letters, whether it is a band, since when, genre, and a few words.
type Made = (&'static str, &'static str, bool, u16, &'static str, &'static str);

#[rustfmt::skip]
const ARTISTS: &[Made] = &[
    ("The Lantern Choir", "", true, 1998, "Folk", "Nine singers from a harbour town who only perform after sunset."),
    ("Juno Vale", "", false, 0, "Pop", "Writes her songs on night buses, and gives each one the number of its line."),
    ("Paper Comets", "", true, 2011, "Indie rock", "Three friends and a borrowed drum kit, which they still have to give back."),
    ("Otis Marlowe", "", false, 0, "Soul", "A voice like warm bread, and a band that has been with him since school."),
    ("Kettle & Crow", "", true, 2016, "Country", "Two cousins, one banjo, and a van that starts on the third try."),
    ("Sölvi Ránsson", "", false, 0, "Classical", "Composes for piano and wind, the kind that comes in through the window."),
    ("湯気", "Yuge", true, 2019, "Electronic", "Slow beats made from the sounds of a kitchen in Kyoto."),
    ("Tin Harbour", "", true, 2004, "Rock", "Loud, punctual, and fond of ships."),
    ("Marisol Quiroga", "", false, 0, "Jazz", "Plays the trumpet as if telling a secret to the back row."),
    ("Static Orchard", "", true, 2013, "Electronic", "Records its songs outdoors and leaves the birds in."),
    ("Bram Oduya", "", false, 0, "Hip hop", "Raps about bus timetables, and makes them sound like legends."),
    ("Velvet Cartographers", "", true, 2008, "Indie rock", "Every album is the map of a town that is not there."),
];

/// Name, its artists' places, what it says itself where that is not their name, date, kind,
/// the letters of the services that have a page of it, and whether it is on the server at
/// home.
type Record = (&'static str, &'static [usize], &'static str, &'static str, &'static str, &'static str, bool);

#[rustfmt::skip]
const ALBUMS: &[Record] = &[
    ("Paper Boats", &[0], "", "2001-05-04", "a", "sadt", true),
    ("Night Bus Hymns", &[1], "", "2024-09-20", "a", "sadyt", false),
    ("How to Fold a Comet", &[2], "", "2019-03-15", "a", "sadb", true),
    ("Butter on Sunday", &[3], "", "2017-11-03", "a", "sad", false),
    ("Third Try", &[4], "", "2021-06-11", "a", "sad", false),
    ("Window Left Open", &[5], "", "2018-02-02", "a", "saq", true),
    ("朝の湯気", &[6], "", "2022-04-08", "a", "sb", false),
    ("Harbour Lights", &[7], "", "2009-10-16", "a", "sadt", true),
    ("The Back Row", &[8], "", "2020-01-24", "a", "sadq", false),
    ("Birds, Mostly", &[9], "", "2023-05-19", "a", "sbc", false),
    ("Line 38, Last Stop", &[10], "", "2025-02-28", "a", "sadyc", false),
    ("A Town Called Elsewhere", &[11], "", "2014-08-29", "a", "sad", false),
    ("Number 12", &[1, 10], "Juno Vale feat. Bram Oduya", "2026-12-11", "s", "say", false),
    ("Snow on the Timetable", &[10], "", "2026-12-04", "a", "sad", false),
    ("Winter Harbour", &[0], "", "2026-11-27", "e", "sa", false),
    ("Moss and Machinery", &[9], "", "2026-11-20", "a", "b", false),
    ("Ferry Songs", &[7, 0], "Tin Harbour & The Lantern Choir", "2026-12-18", "a", "sadt", false),
    ("Tea for the Trumpet", &[8], "", "2026-12-18", "a", "saq", false),
    ("Live at the Boathouse", &[0], "", "2012-07-06", "al", "sa", false),
    ("Greatest Hits, So Far", &[7], "", "2015-10-02", "ac", "sad", false),
    ("Second Kettle", &[4], "", "2024-03-22", "a", "sa", false),
    ("Legend of the Compass", &[11], "", "2010-04-09", "a", "sa", false),
];

/// The demo's songs: how they are called on whichever album it is.
const SONGS: [&str; 10] = [
    "Low Tide",
    "Two Spoons",
    "Everyone Waves",
    "The Long Way to the Shop",
    "Copper Roof",
    "Letters I Folded",
    "Quarter to Rain",
    "A Very Small Parade",
    "Half a Moon",
    "Leave the Light On",
];

const SONG_SHELF: &str = "00";

fn artist_id(place: usize) -> Id {
    Id::parse(&format!("{SONG_SHELF}000000-0000-4000-8a00-{place:012}")).expect("an id")
}

fn album_id(place: usize) -> Id {
    Id::parse(&format!("{SONG_SHELF}000000-0000-4000-8b00-{place:012}")).expect("an id")
}

/// An id as that service writes them.
fn page(letter: char, place: usize) -> String {
    match letter {
        's' => format!("sdemo{place:018}"),
        'y' => format!("yOLAK5uy_demo{place:029}"),
        'c' => format!("cdemo/sets/album-{place}"),
        'b' => format!("bdemo.bandcamp.com/album/album-{place}"),
        letter => format!("{letter}{}", 910_000 + place),
    }
}

fn list() -> String {
    let mut lines = vec![format!("crumpet-music\t1\t{DAY}"), format!("artists\t{}", ARTISTS.len())];
    for (place, (name, latin, group, since, ..)) in ARTISTS.iter().enumerate() {
        let (kind, since) = if *group { ("g", since.to_string()) } else { ("p", String::new()) };
        let pages = format!("s{:022} a{} w{}", place, 900_000 + place, 9_100_000 + place);
        lines.push(format!("{}\t{name}\t{latin}\t{kind}\t{since}\t{}\t{pages}", artist_id(place).short(), 900 - place));
    }
    lines.push(format!("albums\t{}", ALBUMS.len()));
    for (place, (name, by, said, date, kind, at, _)) in ALBUMS.iter().enumerate() {
        let by: Vec<String> = by.iter().map(usize::to_string).collect();
        let pages: Vec<String> = at.chars().map(|letter| page(letter, place)).collect();
        let (id, by, pages) = (album_id(place).short(), by.join(" "), pages.join(" "));
        lines.push(format!("{id}\t{name}\t{by}\t{said}\t{date}\t{kind}\t{}\t{pages}", 800 - place));
    }
    let songs: Vec<String> = (0..12)
        .flat_map(|album| (0..3).map(move |at| (album, at)))
        .map(|(album, at)| format!("{}\t{album}\t\t{}", SONGS[(album * 3 + at) % SONGS.len()], 700 - album * 3 - at))
        .collect();
    lines.push(format!("songs\t{}", songs.len()));
    lines.extend(songs);
    let mut new: Vec<usize> = (0..ALBUMS.len()).filter(|place| ALBUMS[*place].3 > "2026-10-30").collect();
    new.sort_by_key(|place| std::cmp::Reverse(ALBUMS[*place].3));
    let now: Vec<usize> = [1, 10, 7, 0, 2, 9, 3, 8, 6, 5].to_vec();
    for (name, places) in [("new", new), ("now", now)] {
        lines.push(format!("{name}\t{}", places.len()));
        lines.extend(places.iter().map(usize::to_string));
    }
    lines.push("end\n".into());
    lines.join("\n")
}

fn songs() -> String {
    let mut lines = vec![format!("crumpet-songs\t1\t{SONG_SHELF}")];
    for place in 0..ALBUMS.len() {
        let many = many(place);
        lines.push(format!("{}\t{many}", album_id(place)));
        for at in 0..many {
            let (name, seconds) = (SONGS[(place * 3 + at) % SONGS.len()], 150 + (place * 37 + at * 53) % 160);
            lines.push(format!("1\t{}\t{name}\t{seconds}\t", at + 1));
        }
    }
    lines.join("\n") + "\n"
}

fn many(place: usize) -> usize {
    match ALBUMS[place].4 {
        "s" => 1,
        "e" => 4,
        _ => 10,
    }
}

thread_local! {
    /// The published files are not to be had, for whoever tries what is said then: on this
    /// thread alone, as tests run side by side.
    pub static GONE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The published files.
pub(super) fn published(url: &str) -> Option<Changed> {
    if GONE.get() {
        return None;
    }
    let text = match url.strip_prefix(PUBLISHED)? {
        "/music-v1.txt.zst" => list(),
        "/songs-v1/00.txt.zst" => songs(),
        _ => return None,
    };
    let bytes = ruzstd::encoding::compress_to_vec(text.as_bytes(), ruzstd::encoding::CompressionLevel::Fastest);
    Some(Changed { bytes, etag: Some("\"demo\"".into()), modified: None })
}

/// The value of `name` in an address.
fn asked(url: &str, name: &str) -> Option<String> {
    let query = url.split_once('?')?.1;
    let value = query.split('&').find_map(|pair| pair.strip_prefix(name)?.strip_prefix('='))?;
    Some(url_decode(value))
}

/// Where the demo's genres are items.
const GENRES: u32 = 9_200_000;

/// What this module has at an address, or `None` for one that is none of its own.
pub(super) fn get(url: &str) -> Option<String> {
    let value = |kind: &str, value: Value| json!([{ "mainsnak": { "snaktype": "value", "datavalue": { "type": kind, "value": value } }, "rank": "normal" }]);
    if url.starts_with(crate::meta::wikidata::API) {
        let ids = asked(url, "ids")?;
        let entity = |id: &str| -> Option<Value> {
            let number: u32 = id.strip_prefix('Q')?.parse().ok()?;
            if let Some(place) = number.checked_sub(GENRES) {
                let name = ARTISTS.get(place as usize)?.4;
                return Some(json!({ "id": id, "labels": { "en": { "language": "en", "value": name } } }));
            }
            let place = number.checked_sub(9_100_000)? as usize;
            let name = ARTISTS.get(place)?.0;
            Some(json!({
                "id": id,
                "labels": { "en": { "language": "en", "value": name } },
                "claims": {
                    "P18": value("string", format!("Demo artist {place}.jpg").into()),
                    "P136": value("wikibase-entityid", json!({ "id": format!("Q{}", GENRES as usize + place) })),
                },
                "sitelinks": { "enwiki": { "site": "enwiki", "title": format!("Demo artist {place}") } },
            }))
        };
        let found: serde_json::Map<String, Value> =
            ids.split('|').filter_map(|id| Some((id.to_string(), entity(id)?))).collect();
        return (!found.is_empty()).then(|| json!({ "entities": found }).to_string());
    }
    if url.starts_with("https://commons.wikimedia.org/w/api.php?") {
        let titles = asked(url, "titles")?;
        let pages: Vec<Value> = titles
            .split('|')
            .filter_map(|title| {
                let place = title.strip_prefix("File:Demo artist ")?.strip_suffix(".jpg")?;
                Some(json!({ "title": title, "imageinfo": [{
                    "thumburl": format!("{PHOTOS}{place}.jpg"),
                    "descriptionurl": format!("https://commons.wikimedia.org/wiki/File:Demo_artist_{place}.jpg"),
                    "extmetadata": {
                        "Artist": { "value": "Ana Lind" },
                        "LicenseShortName": { "value": "CC BY-SA 4.0" },
                        "LicenseUrl": { "value": "https://creativecommons.org/licenses/by-sa/4.0" },
                    },
                }] }))
            })
            .collect();
        return (!pages.is_empty()).then(|| json!({ "query": { "pages": pages } }).to_string());
    }
    let title = url.strip_prefix("https://en.wikipedia.org/api/rest_v1/page/summary/Demo_artist_")?;
    let made = ARTISTS.get(title.parse::<usize>().ok()?)?;
    Some(json!({ "type": "standard", "title": made.0, "extract": made.5 }).to_string())
}

/// The music on the demo's own Jellyfin. `None` where something else is asked of it.
pub(super) fn on_server(at: &str) -> Option<String> {
    let own = || ALBUMS.iter().enumerate().filter(|(_, album)| album.6);
    let items: Vec<Value> = if at.starts_with("/Artists/AlbumArtists?") {
        let mut places: Vec<usize> = own().flat_map(|(_, album)| album.1).copied().collect();
        places.sort();
        places.dedup();
        let of = |place: usize| {
            json!({ "Name": ARTISTS[place].0, "Id": format!("a{place}"), "Type": "MusicArtist",
                    "ProviderIds": { "MusicBrainzArtist": artist_id(place).to_string() } })
        };
        places.into_iter().map(of).collect()
    } else if at.contains("IncludeItemTypes=MusicAlbum") {
        let of = |(place, album): (usize, &Record)| {
            json!({ "Name": album.0, "Id": format!("m{place}"), "Type": "MusicAlbum",
                    "ProductionYear": album.3[..4].parse::<u16>().ok(), "ChildCount": many(place),
                    "AlbumArtists": [{ "Name": ARTISTS[album.1[0]].0 }], "ImageTags": { "Primary": "demo" },
                    "ProviderIds": { "MusicBrainzReleaseGroup": album_id(place).to_string() } })
        };
        own().map(of).collect()
    } else {
        return None;
    };
    Some(json!({ "TotalRecordCount": items.len(), "Items": items }).to_string())
}

/// The demo's other server, which speaks OpenSubsonic: the same person is on it, with the same
/// password, or with this key.
pub const SERVER: &str = "http://192.168.1.21:4533";
pub const SERVER_KEY: &str = "demo-music-key"; // (not shown)

/// What that server answers. `None` where something else is asked.
pub(super) fn subsonic(url: &str) -> Option<String> {
    use super::watch::{SERVER_NAME, SERVER_PASSWORD};
    use crate::music::subsonic::{key_proof, proof, refusal};
    let (question, said) = url.strip_prefix(SERVER)?.strip_prefix("/rest/")?.split_once(".view?")?;
    let answer = |status: &str, more: Value| {
        let mut inside = json!({ "status": status, "version": "1.16.1", "type": "navidrome",
                                 "serverVersion": "0.58.0", "openSubsonic": true });
        inside.as_object_mut()?.extend(more.as_object()?.clone());
        Some(json!({ "subsonic-response": inside }).to_string())
    };
    let part = |name: &str| said.split('&').find_map(|part| part.strip_prefix(name)?.strip_prefix('='));
    // (Which ways to sign in it has, it tells anyone.)
    if question == "getOpenSubsonicExtensions" {
        let extensions = json!([{ "name": "apiKeyAuthentication", "versions": [1] }]);
        return answer("ok", json!({ "openSubsonicExtensions": extensions }));
    }
    let by_key = part("apiKey").is_some();
    let known = match part("s") {
        Some(salt) => said.ends_with(&proof(SERVER_NAME, SERVER_PASSWORD, salt)),
        None => said.ends_with(&key_proof(SERVER_KEY)),
    };
    if !known {
        let code = if by_key { refusal::WRONG_KEY } else { refusal::WRONG_PASSWORD };
        return answer("failed", json!({ "error": { "code": code, "message": "no" } }));
    }
    let own = || ALBUMS.iter().enumerate().filter(|(place, _)| place % 3 == 1);
    match question {
        "ping" => answer("ok", json!({})),
        "tokenInfo" => answer("ok", json!({ "tokenInfo": { "username": SERVER_NAME } })),
        "getArtists" => {
            let mut places: Vec<usize> = own().map(|(_, album)| album.1[0]).collect();
            places.sort();
            places.dedup();
            let of = |place: usize| {
                json!({ "id": format!("ar{place}"), "name": ARTISTS[place].0, "albumCount": 1,
                        "musicBrainzId": artist_id(place).to_string() })
            };
            let artists: Vec<Value> = places.into_iter().map(of).collect();
            answer("ok", json!({ "artists": { "index": [{ "name": "#", "artist": artists }] } }))
        }
        "getAlbumList2" => {
            let of = |(place, album): (usize, &Record)| {
                json!({ "id": format!("al{place}"), "name": album.0, "artist": ARTISTS[album.1[0]].0,
                        "songCount": many(place), "year": album.3[..4].parse::<u16>().ok() })
            };
            // (All of them at once; the next page has none.)
            let albums: Vec<Value> = if part("offset") == Some("0") { own().map(of).collect() } else { Vec::new() };
            answer("ok", json!({ "albumList2": { "album": albums } }))
        }
        _ => answer("failed", json!({ "error": { "code": 70, "message": "not found" } })),
    }
}

const PHOTOS: &str = "https://upload.wikimedia.org/demo/artist/"; // (not shown)

/// An artist's photo, or an album's cover on the server at home: drawn.
pub(super) fn picture(url: &str) -> Option<Vec<u8>> {
    if let Some(place) = url.strip_prefix(PHOTOS) {
        return Some(photo(place.strip_suffix(".jpg")?.parse().ok()?));
    }
    let key = url.strip_prefix(super::watch::SERVER)?.strip_prefix("/Items/m")?;
    Some(cover(key.split('/').next()?.parse().ok()?))
}

const COLOURS: [[(f32, f32, f32); 2]; 6] = [
    [(34.0, 24.0, 84.0), (238.0, 128.0, 104.0)],
    [(10.0, 62.0, 72.0), (244.0, 196.0, 108.0)],
    [(96.0, 26.0, 52.0), (248.0, 168.0, 140.0)],
    [(24.0, 34.0, 60.0), (120.0, 190.0, 214.0)],
    [(52.0, 70.0, 34.0), (232.0, 222.0, 150.0)],
    [(66.0, 34.0, 92.0), (214.0, 156.0, 232.0)],
];

fn drawn(size: usize, colour: impl Fn(f32, f32) -> (f32, f32, f32)) -> Vec<u8> {
    let mut pixels = Vec::with_capacity(size * size * 3);
    for y in 0..size {
        for x in 0..size {
            let c = colour(x as f32 / size as f32, y as f32 / size as f32);
            pixels.extend([c.0 as u8, c.1 as u8, c.2 as u8]);
        }
    }
    encode_png(size, size, &pixels)
}

fn mix(a: (f32, f32, f32), b: (f32, f32, f32), by: f32) -> (f32, f32, f32) {
    let by = by.clamp(0.0, 1.0);
    (a.0 + (b.0 - a.0) * by, a.1 + (b.1 - a.1) * by, a.2 + (b.2 - a.2) * by)
}

/// Somebody on a stage, from behind the light.
fn photo(place: usize) -> Vec<u8> {
    let [dark, light] = COLOURS[place % COLOURS.len()];
    let lean = 0.42 + 0.04 * (place % 5) as f32;
    drawn(400, |x, y| {
        let glow = 1.25 - ((x - lean).powi(2) + (y - 0.4).powi(2)).sqrt() * 1.9;
        let head = (x - lean).powi(2) + (y - 0.42).powi(2) < 0.0125;
        let shoulders = y > 0.6 && ((x - lean) / 0.3).powi(2) + ((y - 1.0) / 0.42).powi(2) < 1.0;
        if head || shoulders {
            mix(dark, (0.0, 0.0, 0.0), 0.45)
        } else {
            mix(dark, light, glow)
        }
    })
}

/// Rings and a horizon.
fn cover(place: usize) -> Vec<u8> {
    let [dark, light] = COLOURS[(place * 5 + 1) % COLOURS.len()];
    drawn(400, |x, y| {
        let far = ((x - 0.5).powi(2) + (y - 0.62).powi(2)).sqrt();
        let ring = ((far * (14.0 + (place % 4) as f32 * 3.0)) as usize).is_multiple_of(2);
        match (y > 0.62, ring) {
            (true, _) => mix(dark, light, (y - 0.62) * 0.9),
            (false, true) => light,
            (false, false) => mix(dark, light, 0.35),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::super::{watch, DemoHttp};
    use super::*;
    use crate::http::Http;
    use crate::music::front::{self, Row, Theirs};
    use crate::music::{about, load, shelf, Ask};
    use crate::watch::shelf::{Server, Software};

    #[test]
    fn the_demo_has_music_in_every_row_and_on_its_server() {
        let cache = std::env::temp_dir().join(format!("crumpet-demo-music-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&cache);
        let (http, ask) = (DemoHttp, Ask::new("en", "US", cache.clone()));
        let list = load(&http, &ask).unwrap();
        let server = Server {
            software: Software::Jellyfin,
            id: "a771c0000000".into(),
            name: "Attic".into(),
            address: watch::SERVER.into(),
            user: "ana1".into(),
            who: "Ana".into(),
            token: "demoservertoken".into(),
            device: "demo".into(),
        };
        let theirs = Theirs { shelves: vec![shelf::read(&http, &server).unwrap()], ..Theirs::default() };
        let rows = front::rows(&theirs);
        assert_eq!(rows[0], Row::Own);
        // (The other server has other albums, and no covers.)
        let other = Server {
            software: Software::Subsonic,
            address: SERVER.into(),
            token: crate::music::subsonic::proof(watch::SERVER_NAME, watch::SERVER_PASSWORD, "abcdef"),
            ..server.clone()
        };
        let other = shelf::read(&http, &other).unwrap();
        assert!(other.albums.len() > 3 && other.albums.iter().all(|album| !album.pictured));
        for row in rows.iter().chain(&front::found(&theirs, "harbour")) {
            let shown = row.read(&list, &theirs);
            // (No song has a harbour in it.)
            assert_eq!(shown.cards.is_empty(), *row == Row::SongsFound("harbour".into()), "{row:?}");
        }
        let page = front::album(&list, &theirs, &ask, album_id(0)).unwrap();
        assert_eq!((page.own.len(), page.at[0].service.id), (1, "spotify"));
        assert_eq!(front::songs(&http, &theirs, &ask, album_id(0)).unwrap().len(), 10);
        let more = about::artist(&http, &ask, &page.artists[0].pages).unwrap();
        assert_eq!(more.genres, ["Folk"]);
        assert!(more.about.is_some());
        let at = cache.join("picture.png");
        for picture in [more.portrait.unwrap().url, page.picture.unwrap()] {
            DemoHttp.download(&picture, &at, &mut |_, _| true).unwrap();
            assert!(std::fs::read(&at).unwrap().starts_with(b"\x89PNG"));
        }
        std::fs::remove_dir_all(&cache).unwrap();
    }
}
