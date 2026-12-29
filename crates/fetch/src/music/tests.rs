use super::front::{self, Card, Opens, Row, Theirs};
use super::services::{way, Leads, What};
use super::shelf::{Ids, Item, Shelf};
use super::*;
use crate::http::Changed;
use crate::parental::Policy;
use crate::watch::front::Choices;
use crate::watch::shelf::Software;
use std::sync::Mutex;

const PUNK: &str = "056e4f3e-d505-4dad-8ec1-d04f521cbb56";
const ROS: &str = "f6f2326f-6b25-4170-b89d-e235b25508e8";
const RADIO: &str = "a74b1b7f-71a5-4011-9441-d0b5e4122711";
const DISCOVERY: &str = "48117b90-a16e-34ca-a514-19c702df1158";
const TAKK: &str = "0b0e4477-4b04-3683-8f01-5a4544c36b41";
const LIVE: &str = "c4c1fd8b-1a3e-3b4a-9d0c-1c7a6b8d2e3f";
const LUCKY: &str = "aa997ea0-2936-40bd-884d-3af8a0e064dc";

fn id(text: &str) -> Id {
    Id::parse(text).unwrap()
}

/// A list as it is published. `{n}` stands for an id in its short form.
fn text() -> String {
    let lines = [
        "crumpet-music|1|2026-12-29".to_string(),
        "artists|3".into(),
        format!("{}|Radiohead||g|1991|900|w44190 s4Z8W4fKeB5YxbusRsdQVPb", id(RADIO).short()),
        format!("{}|Daft Punk||g|1993|800|s4tZwfgrHOc3mvqYlEYSvVi w185828 cdaftpunkofficialmusic", id(PUNK).short()),
        format!("{}|Sigur Rós|Sigur Ros|g|1994|300|", id(ROS).short()),
        "albums|4".into(),
        format!(
            "{}|Discovery|1||2001-02-26|a|700|s2noRn2Aes5aoNVsU6iWThc bdaftpunk.bandcamp.com/album/discovery",
            id(DISCOVERY).short()
        ),
        format!("{}|Takk…|2||2005-09|a|200|", id(TAKK).short()),
        format!("{}|Alive 2007|1||2007-11-19|al|90|", id(LIVE).short()),
        format!("{}|Get Lucky|1 0|Daft Punk feat. Radiohead|2026-12-19|s|80|", id(LUCKY).short()),
        "songs|3".into(),
        "One More Time|0||650".into(),
        "Get Lucky|3|Daft Punk feat. Radiohead|600".into(),
        "Hoppípolla|1||150".into(),
        "new|1".into(),
        "3".into(),
        "now|2".into(),
        "0".into(),
        "1".into(),
        "end".into(),
    ];
    lines.join("\n").replace('|', "\t") + "\n"
}

fn list() -> List {
    List::read(&text()).unwrap()
}

fn ask() -> Ask {
    Ask::new("de", "AT", std::env::temp_dir())
}

#[test]
fn an_id_is_the_same_in_both_its_forms() {
    assert_eq!(id(PUNK).to_string(), PUNK);
    // [Made with another program: Python's `base64.urlsafe_b64encode`.]
    assert_eq!(id(PUNK).short(), "BW5PPtUFTa2OwdBPUhy7Vg");
    assert_eq!(id(DISCOVERY).short(), "SBF7kKFuNMqlFBnHAt8RWA");
    // Letters that fill the same bytes and are no id.
    for wrong in ["", "056e4f3e-d505-4dad-8ec1-d04f521cbb5", "056e4f3e-d505-4dad-8ec1-d04f521cbb5ü", &"z".repeat(32)] {
        assert_eq!(Id::parse(wrong), None, "{wrong}");
    }
}

#[test]
fn the_list_is_read() {
    let list = list();
    assert_eq!(list.day, "2026-12-29");
    let punk = list.artist_by_id(id(PUNK)).unwrap();
    assert_eq!((punk.place, punk.name.as_str(), punk.group, punk.since), (1, "Daft Punk", true, Some(1993)));
    assert_eq!(punk.pages.wikidata().as_deref(), Some("Q185828"));
    assert_eq!(punk.pages.services().map(|service| service.id).collect::<Vec<_>>(), ["spotify", "soundcloud"]);

    let album = list.album_by_id(id(DISCOVERY)).unwrap();
    assert_eq!((album.by.as_str(), album.year(), album.kind), ("Daft Punk", Some(2001), Kind::Album));
    let single = list.album_by_id(id(LUCKY)).unwrap();
    assert_eq!((single.by.as_str(), single.artists), ("Daft Punk feat. Radiohead", vec![1, 0]));
    assert_eq!(list.album_by_id(id(LIVE)).unwrap().kind, Kind::Live);
    assert_eq!(list.album_by_id(id(PUNK)), None);

    let names = |albums: Vec<Album>| albums.into_iter().map(|album| album.name).collect::<Vec<_>>();
    assert_eq!(names(list.albums_of(&punk)), ["Get Lucky", "Alive 2007", "Discovery"]);
    assert_eq!(names(list.new_albums().collect()), ["Get Lucky"]);
    assert_eq!(names(list.now().collect()), ["Discovery", "Takk…"]);
    let songs = list.songs_of(&punk, 10);
    assert_eq!(songs[0].name, "One More Time");
    assert_eq!(songs[0].by, "Daft Punk");
}

#[test]
fn a_list_that_is_cut_off_or_wrong_is_not_taken() {
    let whole = text();
    assert!(List::read(&whole).is_ok());
    // Wherever it was cut.
    for at in (0..whole.len() - 1).filter(|at| whole.is_char_boundary(*at)) {
        assert!(List::read(&whole[..at]).is_err() || whole[..at].ends_with("end"), "cut at {at}");
    }
    for (good, wrong) in [
        ("crumpet-music\t1\t", "crumpet-music\t2\t"),
        ("\nnew\t1\n3\n", "\nnew\t1\n4\n"),
        ("\nartists\t3\n", "\nartists\t4\n"),
        ("\nartists\t3\n", "\nartists\t2\n"),
        ("\n", "<!DOCTYPE html>\n"),
    ] {
        assert!(whole.contains(good));
        assert!(List::read(&whole.replacen(good, wrong, 1)).is_err(), "{wrong}");
    }
}

fn found(words: &str) -> (Vec<String>, Vec<String>, Vec<String>) {
    let found = list().find(words, 10);
    (
        found.artists.into_iter().map(|one| one.name).collect(),
        found.albums.into_iter().map(|one| one.name).collect(),
        found.songs.into_iter().map(|one| one.name).collect(),
    )
}

#[test]
fn a_search_finds_it_as_people_type() {
    assert_eq!(found("sigur ros").0, ["Sigur Rós"]);
    assert_eq!(found("SIGUR RÓS").0, ["Sigur Rós"]);
    assert_eq!(found("daftpunk").0, ["Daft Punk"]);
    assert_eq!(found("daf pun").0, ["Daft Punk"]);
    assert_eq!(found("hoppipolla").2, ["Hoppípolla"]);
    assert_eq!(found("takk").1, ["Takk…"]);
    for (typed, name) in [("Tiësto Beyoncé", "tiesto beyonce"), ("Mónica Ångström", "monica angstrom")] {
        assert_eq!(list::folded(typed).trim(), name);
    }
    for (letters, plain) in [("àçďèĝĥìĵķłñ", "acdeghijkln"), ("òóôõöøōŏőơọỏốồổỗộớờợ", "oooooooooooooooooooo")]
    {
        assert_eq!(list::folded(letters).trim(), plain);
    }
    // By who it is by, but not everything they made for their name alone.
    assert_eq!(found("discovery daft punk").1, ["Discovery"]);
    assert_eq!(found("daft punk").1, Vec::<String>::new());
    // The middle of a word is no hit.
    assert_eq!(found("unk"), Default::default());
    for nothing in ["", "   ", "!?"] {
        assert_eq!(list().find(nothing, 10), Found::default(), "{nothing:?}");
    }
}

#[test]
fn every_service_opens_it_or_a_search_for_it() {
    let list = list();
    let (discovery, takk) = (list.album(0).unwrap(), list.album(1).unwrap());
    let punk = list.artist(1).unwrap();
    let at = |service: &str, what: What| {
        let way = way(services::by_id(service).unwrap(), what, &ask());
        (way.url, way.leads)
    };
    let title = |url: &str| (url.to_string(), Leads::Title);
    let search = |url: &str| (url.to_string(), Leads::Search);
    assert_eq!(at("spotify", What::Album(&discovery)), title("https://open.spotify.com/album/2noRn2Aes5aoNVsU6iWThc"));
    assert_eq!(at("bandcamp", What::Album(&discovery)), title("https://daftpunk.bandcamp.com/album/discovery"));
    assert_eq!(at("soundcloud", What::Artist(&punk)), title("https://soundcloud.com/daftpunkofficialmusic"));
    assert_eq!(
        at("spotify", What::Album(&takk)),
        search("https://open.spotify.com/search/Sigur%20R%C3%B3s%20Takk%E2%80%A6")
    );
    assert_eq!(
        at("apple-music", What::Song("One More Time", "Daft Punk")),
        search("https://music.apple.com/at/search?term=Daft%20Punk%20One%20More%20Time")
    );
    // One without a search known has its front page, and says so.
    assert_eq!(at("qobuz", What::Album(&takk)).1, Leads::Front);
    // Everything leads to a page of that service's own.
    for service in services::ALL {
        let site = service.front.trim_start_matches("https://").trim_start_matches("www.").trim_end_matches('/');
        let site = site.split_once('.').filter(|(_, rest)| rest.contains('.')).map_or(site, |(_, rest)| rest);
        for what in [What::Artist(&punk), What::Album(&discovery), What::Album(&takk)] {
            let url = way(service, what, &ask()).url;
            let host = url.strip_prefix("https://").unwrap().split('/').next().unwrap();
            assert!(host == site || host.ends_with(&format!(".{site}")), "{url} for {site}");
        }
        assert_eq!(services::Service::of_plugin(&service.plugin()), Some(service));
    }
}

/// What anyone can write at MusicBrainz becomes part of an address.
#[test]
fn an_id_that_is_not_the_services_own_is_searched_for() {
    for (service, wrong) in [
        ("spotify", "s../../evil00000000000"),
        ("bandcamp", "bevil.example.org"),
        ("bandcamp", "bevil.example/x.bandcamp.com/album/a"),
        ("bandcamp", "bx.bandcamp.com/album/../../y"),
        ("soundcloud", "cartist/likes"),
        ("deezer", "d12a"),
        ("youtube-music", "yOLAK?x=1"),
        ("tidal", "t"),
    ] {
        let list = text().replace("s2noRn2Aes5aoNVsU6iWThc bdaftpunk.bandcamp.com/album/discovery", wrong);
        let album = List::read(&list).unwrap().album(0).unwrap();
        let way = way(services::by_id(service).unwrap(), What::Album(&album), &ask());
        assert_eq!(way.leads, Leads::Search, "{wrong} gave {}", way.url);
    }
}

/// A file's name, what is in it, and its etag.
type File = (&'static str, Vec<u8>, &'static str);

/// A place that publishes, with what it was asked.
struct Place {
    files: Mutex<Vec<File>>,
    asked: Mutex<Vec<(String, Option<String>)>>,
}

impl Http for Place {
    fn get(&self, url: &str) -> Result<String> {
        Err(Error::NotFound(url.into()))
    }
    fn get_if_changed(&self, url: &str, etag: Option<&str>, _: Option<&str>, _: u64) -> Result<Option<Changed>> {
        self.asked.lock().unwrap().push((url.into(), etag.map(str::to_string)));
        let files = self.files.lock().unwrap();
        let found = files.iter().find(|(file, ..)| url.ends_with(file));
        let (_, bytes, tag) = found.ok_or_else(|| Error::Network("no connection".into()))?;
        if etag == Some(*tag) {
            return Ok(None);
        }
        Ok(Some(Changed { bytes: bytes.clone(), etag: Some(tag.to_string()), modified: None }))
    }
    fn download(&self, _: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        unreachable!()
    }
}

fn packed(text: &str) -> Vec<u8> {
    ruzstd::encoding::compress_to_vec(text.as_bytes(), ruzstd::encoding::CompressionLevel::Fastest)
}

/// A folder of its own, gone after the test.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let folder = std::env::temp_dir().join(format!("crumpet-music-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        Folder(folder)
    }
    fn ask(&self) -> Ask {
        Ask { cache: self.0.clone(), ..ask() }
    }
    /// As if it had last been looked for so many days ago.
    fn aged(&self, days: u64) {
        let file = self.0.join("music-v1.txt.zst.json");
        let mut stamp: Stamp = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        stamp.looked -= days * 24 * 60 * 60;
        std::fs::write(file, serde_json::to_vec(&stamp).unwrap()).unwrap();
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn the_list_is_fetched_once_a_week_and_only_if_it_changed() {
    let folder = Folder::new("weekly");
    let place =
        Place { files: Mutex::new(vec![("/music-v1.txt.zst", packed(&text()), "one")]), asked: Mutex::default() };
    let asked = || std::mem::take(&mut *place.asked.lock().unwrap());
    let day = |ask: &Ask| load(&place, ask).unwrap().day;
    let ask = folder.ask();
    assert_eq!(day(&ask), "2026-12-29");
    assert_eq!(asked(), [(format!("{PUBLISHED}/music-v1.txt.zst"), None)]);
    // Within the week nobody is asked.
    folder.aged(6);
    assert_eq!(day(&ask), "2026-12-29");
    assert_eq!(asked(), []);
    // After it, with what tells whether it changed; and then not again.
    folder.aged(2);
    assert_eq!(day(&ask), "2026-12-29");
    assert_eq!(asked()[0].1.as_deref(), Some("one"));
    assert_eq!(day(&ask), "2026-12-29");
    assert_eq!(asked(), []);
    // A newer one is taken.
    let newer = text().replace("2026-12-29", "2027-01-29");
    *place.files.lock().unwrap() = vec![("/music-v1.txt.zst", packed(&newer), "two")];
    folder.aged(8);
    assert_eq!(day(&ask), "2027-01-29");
    // One that is broken is not, nor is a page that says something else; what was there stays.
    for (tag, bytes) in [("three", packed(&newer[..300])), ("four", b"<html>".to_vec())] {
        *place.files.lock().unwrap() = vec![("/music-v1.txt.zst", bytes, tag)];
        folder.aged(8);
        assert_eq!(day(&ask), "2027-01-29", "{tag}");
    }
    // Without a connection too.
    *place.files.lock().unwrap() = Vec::new();
    folder.aged(8);
    assert_eq!(day(&ask), "2027-01-29");
    // Another place's list is another one.
    let elsewhere = Ask { from: "https://example.org/lists/".into(), ..folder.ask() };
    asked();
    assert!(load(&place, &elsewhere).is_err());
    assert_eq!(asked(), [("https://example.org/lists/music-v1.txt.zst".to_string(), None)]);
}

#[test]
fn an_albums_songs_are_in_the_file_of_many() {
    let folder = Folder::new("songs");
    let songs_text = format!(
        "crumpet-songs\t1\t48\n{}\t1\n1\t1\tOther\t10\t\n{DISCOVERY}\t3\n1\t1\tOne More Time\t320\t\n1\t2\tAerodynamic\t\t\n2\t1\tFace to Face\t240\tDaft Punk feat. Todd Edwards\n",
        DISCOVERY.replace("4811", "4800")
    );
    let place = Place {
        files: Mutex::new(vec![("/songs-v1/48.txt.zst", packed(&songs_text), "one")]),
        asked: Mutex::default(),
    };
    let found = songs(&place, &folder.ask(), id(DISCOVERY)).unwrap();
    let lines: Vec<String> =
        found.iter().map(|t| format!("{}-{} {} {:?} {}", t.disc, t.number, t.name, t.seconds, t.by)).collect();
    assert_eq!(
        lines,
        [
            "1-1 One More Time Some(320) ",
            "1-2 Aerodynamic None ",
            "2-1 Face to Face Some(240) Daft Punk feat. Todd Edwards"
        ]
    );
    // One that is not in it has none, and that is no error.
    assert_eq!(songs(&place, &folder.ask(), id(&DISCOVERY.replace("4811", "4899"))).unwrap(), []);
    // Another file in its place is not taken for it.
    let wrong = songs_text.replace("songs\t1\t48", "songs\t1\t49");
    assert!(tracks(&wrong, "48", DISCOVERY).is_err());
    // Neither place is told which album it was.
    assert!(place.asked.lock().unwrap().iter().all(|(url, _)| !url.contains(DISCOVERY)));
}

fn shelf(software: Software, albums: Vec<Item>) -> Shelf {
    Shelf {
        software,
        server: "abc".into(),
        user: "me".into(),
        name: "Keller".into(),
        address: "http://nas:8096".into(),
        artists: vec![Item { key: "9".into(), name: "Daft Punk".into(), ..Item::default() }],
        albums,
        read: 0,
    }
}

fn discovery() -> Item {
    Item {
        key: "1".into(),
        name: "Discovery".into(),
        by: "Daft Punk".into(),
        year: Some(2001),
        songs: Some(14),
        ids: Ids { group: Some(id(DISCOVERY)), ..Ids::default() },
        pictured: true,
    }
}

fn demo() -> Item {
    Item { key: "2".into(), name: "Our Demo Tape".into(), by: "My Band".into(), ..Item::default() }
}

fn names(cards: &[Card]) -> Vec<&str> {
    cards.iter().map(|card| card.name.as_str()).collect()
}

#[test]
fn what_is_their_own_comes_first() {
    let list = list();
    let nobody = Theirs::default();
    let keys = |rows: Vec<Row>| rows.iter().map(Row::key).collect::<Vec<_>>();
    assert_eq!(keys(front::rows(&nobody)), ["new", "now", "artists", "best"]);
    let theirs = Theirs { shelves: vec![shelf(Software::Jellyfin, vec![discovery(), demo()])], ..Theirs::default() };
    assert_eq!(keys(front::rows(&theirs)), ["own", "new", "now", "artists", "best"]);
    assert_eq!(
        keys(front::found(&theirs, "daft  punk ")),
        ["own-found", "artists-found", "albums-found", "songs-found"]
    );
    assert_eq!(front::found(&theirs, "  "), []);

    // One the list has is opened here, one it has not on the server.
    let own = Row::Own.read(&list, &theirs).cards;
    assert_eq!(names(&own), ["Discovery", "Our Demo Tape"]);
    assert_eq!(own[0].opens, Opens::Album(id(DISCOVERY)));
    assert_eq!(own[0].picture.as_deref(), Some("http://nas:8096/Items/1/Images/Primary?maxWidth=400"));
    assert!(matches!(&own[1].opens, Opens::Own(url) if url.starts_with("http://nas:8096/web/")));
    assert_eq!(names(&Row::OwnFound("punk disc".into()).read(&list, &theirs).cards), ["Discovery"]);

    let now = Row::Now.read(&list, &theirs).cards;
    assert_eq!(now.iter().map(|card| card.own).collect::<Vec<_>>(), [true, false]);
    let artists = Row::Artists.read(&list, &theirs).cards;
    assert_eq!(artists.iter().map(|card| card.own).collect::<Vec<_>>(), [false, true, false]);

    let page = front::album(&list, &theirs, &ask(), id(DISCOVERY)).unwrap();
    assert_eq!((page.own.len(), page.own[0].server.as_str(), page.own[0].songs), (1, "Keller", Some(14)));
    assert!(page.picture.is_some());
    assert_eq!(page.artists[0].name, "Daft Punk");
    assert_eq!(front::artist(&list, &theirs, &ask(), id(PUNK)).unwrap().own.len(), 1);

    // A server that is switched off is not looked in.
    let off = Theirs { choices: Choices { off: vec!["server:jellyfin".into()] }, ..theirs };
    assert_eq!(keys(front::rows(&off)), ["new", "now", "artists", "best"]);
    assert_eq!(front::album(&list, &off, &ask(), id(DISCOVERY)).unwrap().own, []);
}

#[test]
fn a_page_has_the_services_that_are_on_and_those_with_the_album_first() {
    let list = list();
    let services = |theirs: &Theirs| -> Vec<&str> {
        let page = front::album(&list, theirs, &ask(), id(DISCOVERY)).unwrap();
        page.at.iter().map(|at| at.service.id).collect()
    };
    let all = services(&Theirs::default());
    assert_eq!(all[..3], ["spotify", "bandcamp", "youtube-music"]);
    assert_eq!(all.len(), services::ALL.len());
    let off = Theirs { choices: Choices { off: vec!["music:spotify".into()] }, ..Theirs::default() };
    assert_eq!(services(&off)[..2], ["bandcamp", "youtube-music"]);

    let page = front::artist(&list, &Theirs::default(), &ask(), id(PUNK)).unwrap();
    assert_eq!(names(&page.albums), ["Get Lucky", "Alive 2007", "Discovery"]);
    assert_eq!(names(&page.songs), ["One More Time", "Get Lucky"]);
    assert_eq!(page.songs[0].opens, Opens::Album(id(DISCOVERY)));
    assert_eq!(front::artist(&list, &Theirs::default(), &ask(), id(DISCOVERY)), None);
}

#[test]
fn family_mode_leaves_out_what_says_it_is_for_adults() {
    let list = List::read(&text().replace("Takk…", "Hentai Hits")).unwrap();
    let family = Theirs { policy: Policy { family_mode: true, ..Policy::default() }, ..Theirs::default() };
    assert_eq!(names(&Row::Now.read(&list, &Theirs::default()).cards), ["Discovery", "Hentai Hits"]);
    assert_eq!(names(&Row::Now.read(&list, &family).cards), ["Discovery"]);
    assert_eq!(names(&Row::AlbumsFound("hits".into()).read(&list, &family).cards), Vec::<&str>::new());
    // Nor by the way through its artist, or by its id.
    let ros = front::artist(&list, &family, &ask(), id(ROS)).unwrap();
    assert_eq!(names(&ros.albums), Vec::<&str>::new());
    assert_eq!(front::album(&list, &family, &ask(), id(TAKK)), None);
}

/// Wikidata, Commons and Wikipedia, with what was asked.
struct Wikis(Mutex<Vec<String>>);

impl Http for Wikis {
    fn get(&self, url: &str) -> Result<String> {
        self.0.lock().unwrap().push(url.into());
        let photo = |name: &str| serde_json::json!([{ "mainsnak": { "snaktype": "value", "datavalue": { "type": "string", "value": name } }, "rank": "normal" }]);
        let genre = |id: &str| serde_json::json!([{ "mainsnak": { "snaktype": "value", "datavalue": { "type": "wikibase-entityid", "value": { "id": id } } }, "rank": "normal" }]);
        let picture = |title: &str, url: &str, licence: &str| {
            serde_json::json!({ "title": title, "imageinfo": [{
                "thumburl": url,
                "descriptionurl": "https://commons.wikimedia.org/wiki/File:x",
                "extmetadata": {
                    "Artist": { "value": "<a href=\"//x\">Jane  Doe</a>" },
                    "LicenseShortName": { "value": licence },
                    "LicenseUrl": { "value": "https://creativecommons.org/licenses/by-sa/4.0" },
                },
            }] })
        };
        let answer = if url.contains("props=labels&") {
            serde_json::json!({ "entities": { "Q20502": { "id": "Q20502", "labels": { "de": { "language": "de", "value": "House" } } } } })
        } else if url.contains("wbgetentities") {
            serde_json::json!({ "entities": {
                "Q1": { "id": "Q1", "claims": { "P18": photo("Punk.jpg"), "P136": genre("Q20502") },
                    "sitelinks": { "dewiki": { "site": "dewiki", "title": "Daft Punk" } } },
                "Q2": { "id": "Q2", "claims": { "P18": photo("Unknown.jpg") } },
                "Q3": { "id": "Q3", "claims": { "P18": photo("Elsewhere.jpg") } },
                "Q4": { "id": "Q4", "claims": {} },
            } })
        } else if url.contains("commons.wikimedia.org") {
            let at = "https://upload.wikimedia.org/thumb/x.jpg";
            serde_json::json!({ "query": { "pages": [
                picture("File:Punk.jpg", at, "CC BY-SA 4.0"),
                picture("File:Unknown.jpg", at, ""),
                picture("File:Elsewhere.jpg", "https://example.org/x.jpg", "CC0"),
            ] } })
        } else if url.contains("de.wikipedia.org/api") {
            serde_json::json!({ "type": "standard", "title": "Daft Punk", "extract": "Ein Duo aus Paris." })
        } else {
            return Err(Error::NotFound(url.into()));
        };
        Ok(answer.to_string())
    }
    fn download(&self, _: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        unreachable!()
    }
}

/// A picture is shown only with who made it and what it may be used under.
#[test]
fn a_photo_comes_with_its_licence_or_not_at_all() {
    let folder = Folder::new("photos");
    let wikis = Wikis(Mutex::default());
    let items: Vec<String> = ["Q1", "Q2", "Q3", "Q4"].map(String::from).to_vec();
    let found = about::portraits(&wikis, &folder.ask(), &items).unwrap();
    assert_eq!(found.keys().collect::<Vec<_>>(), ["Q1"]);
    assert_eq!(found["Q1"].credit(), "Jane Doe, CC BY-SA 4.0");
    assert_eq!(found["Q1"].licence_url, "https://creativecommons.org/licenses/by-sa/4.0");
    // Asked again, the answers are still here.
    let asked = std::mem::take(&mut *wikis.0.lock().unwrap());
    assert_eq!(asked.len(), 2);
    assert_eq!(about::portraits(&wikis, &folder.ask(), &items).unwrap(), found);
    assert_eq!(*wikis.0.lock().unwrap(), Vec::<String>::new());
}

#[test]
fn a_page_has_a_photo_genres_and_words() {
    let folder = Folder::new("about");
    let wikis = Wikis(Mutex::default());
    let of = |item: &str| {
        let list = text().replace("w185828", item);
        List::read(&list).unwrap().artist_by_id(id(PUNK)).unwrap().pages
    };
    let more = about::artist(&wikis, &folder.ask(), &of("w1")).unwrap();
    assert_eq!(more.genres, ["House"]);
    assert_eq!(more.about.unwrap().text, "Ein Duo aus Paris.");
    assert!(more.portrait.is_some());
    // An album's has no picture: it would be of the cover.
    assert_eq!(about::album(&wikis, &folder.ask(), &of("w1")).unwrap().portrait, None);
    // Of one Wikidata does not have nobody is asked.
    wikis.0.lock().unwrap().clear();
    assert_eq!(about::artist(&wikis, &folder.ask(), &of("x1")).unwrap(), about::More::default());
    assert_eq!(*wikis.0.lock().unwrap(), Vec::<String>::new());
}
