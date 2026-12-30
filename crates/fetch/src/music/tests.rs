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
    for one in [PUNK, ROS, RADIO] {
        assert_eq!(list.artist_by_id(id(one)).unwrap().id, id(one));
    }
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
    // However a mark is written, and in letters that have no marks here.
    for (name, typed) in [
        ("Những Kẻ Mộng Mơ\t", "nhung ke mong mo"),
        ("Những Kẻ Mộng Mơ\t", "Nhu\u{31b}\u{303}ng Ke\u{309} Mo\u{323}\u{302}ng Mo\u{31b}"),
        ("Phở\t", "pho"),
        ("Ёлка\tYolka", "елка"),
        ("Έλενα\t", "Ελενα"),
        ("ＴＲＦ\t", "trf"),
        ("ﾌﾟﾙ\t", "プル"),
        ("İbrahim\t", "ibrahim"),
        ("방탄소년단\tBTS", "방탄"),
        // Names without spaces are found from anywhere within.
        ("朝の湯気\t", "湯気"),
        ("城里的月光\t", "月光"),
    ] {
        let list = List::read(&text().replace("Sigur Rós\tSigur Ros", name)).unwrap();
        assert!(list.find(typed, 10).artists.iter().any(|one| one.id == id(ROS)), "{typed} for {name}");
    }
    // One who is called just this is before those who begin with it, also in Latin letters.
    let kino = text().replace("Radiohead\t\t", "Kinobe\t\t").replace("Sigur Rós\tSigur Ros", "Кино\tKino");
    let kino = List::read(&kino).unwrap().find("kino", 10).artists;
    assert_eq!(kino.iter().map(|one| one.name.as_str()).collect::<Vec<_>>(), ["Кино", "Kinobe"]);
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
    // A page of the right kind, in the person's country.
    let own = text()
        .replace("s2noRn2Aes5aoNVsU6iWThc bdaft", "a697194953 t1550545 bdaft")
        .replace("w185828", "a5468295 t8847");
    let own = List::read(&own).unwrap();
    let page = |service: &str, what: What| way(services::by_id(service).unwrap(), what, &ask()).url;
    let (album, artist) = (own.album(0).unwrap(), own.artist(1).unwrap());
    assert_eq!(page("apple-music", What::Album(&album)), "https://music.apple.com/at/album/697194953");
    assert_eq!(page("apple-music", What::Artist(&artist)), "https://music.apple.com/at/artist/5468295");
    assert_eq!(page("tidal", What::Album(&album)), "https://tidal.com/album/1550545");
    assert_eq!(page("tidal", What::Artist(&artist)), "https://tidal.com/artist/8847");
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
        ("amazon-music", "z"),
        // (An artist's name there, which as an address would be a machine at home.)
        ("bandcamp", "brouter"),
        ("soundcloud", "cartist"),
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
    fn get_if_changed(&self, url: &str, etag: Option<&str>, _: Option<&str>, most: u64) -> Result<Option<Changed>> {
        assert!(most <= 64 << 20, "a file of any size would be taken");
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
        self.looked(|looked| looked - days * 24 * 60 * 60);
    }
    fn looked(&self, at: impl Fn(u64) -> u64) {
        let file = self.0.join("music-v1.txt.zst.json");
        let mut stamp: Stamp = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        stamp.looked = at(stamp.looked);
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
        asked();
        assert_eq!(day(&ask), "2027-01-29", "{tag}");
        // It is not fetched again for each page, but it is within the day.
        assert_eq!((day(&ask).as_str(), asked().len()), ("2027-01-29", 1));
        folder.looked(|looked| looked - 2 * 60 * 60);
        assert_eq!((day(&ask).as_str(), asked().len()), ("2027-01-29", 1));
    }
    // Without a connection too.
    *place.files.lock().unwrap() = Vec::new();
    folder.aged(8);
    assert_eq!(day(&ask), "2027-01-29");
    // A clock that was put back since does not keep it from being looked for.
    folder.looked(|looked| looked + 400 * 24 * 60 * 60);
    asked();
    day(&ask);
    assert_eq!(asked().len(), 1);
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

#[test]
fn a_cover_on_the_persons_own_server_is_known_by_its_address() {
    let theirs = Theirs { shelves: vec![shelf(Software::Jellyfin, Vec::new())], ..Theirs::default() };
    assert!(theirs.at_home("http://nas:8096/Items/1/Images/Primary").is_some());
    for other in ["http://nas:80961/x", "https://upload.wikimedia.org/1.jpg", ""] {
        assert!(theirs.at_home(other).is_none(), "{other}");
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
    // (The first is a single.)
    assert_eq!(page.how_many_albums(), 2);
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

/// There is another way to the same thing: a search, its artist, a song on it, their server.
#[test]
fn family_mode_holds_on_every_way_there() {
    let list = text().replace("Hoppípolla", "Hentai Song").replace("Radiohead\t\tg", "Hentai Band\t\tg");
    let list = List::read(&list.replace("One More Time", "Hentai Time")).unwrap();
    let mut tape = demo();
    tape.name = "Hentai Tape".into();
    let policy = Policy { family_mode: true, ..Policy::default() };
    let family =
        Theirs { policy, shelves: vec![shelf(Software::Jellyfin, vec![discovery(), tape])], ..Theirs::default() };
    assert_eq!(names(&Row::Own.read(&list, &family).cards), ["Discovery"]);
    assert_eq!(Row::SongsFound("hentai".into()).read(&list, &family).cards, []);
    assert_eq!(Row::ArtistsFound("hentai".into()).read(&list, &family).cards, []);
    assert_eq!(names(&Row::Artists.read(&list, &family).cards), ["Daft Punk", "Sigur Rós"]);
    assert_eq!(front::artist(&list, &family, &ask(), id(RADIO)), None);
    // (Nor "Get Lucky", which is theirs too by its artists, whatever it says of itself.)
    let page = front::artist(&list, &family, &ask(), id(PUNK)).unwrap();
    assert_eq!((names(&page.songs), names(&page.albums)), (vec![], vec!["Alive 2007", "Discovery"]));
    assert_eq!(front::album(&list, &family, &ask(), id(LUCKY)), None);
    // A song is left out with the album it leads to.
    let list = List::read(&text().replace("Discovery", "Hentai Hits")).unwrap();
    assert_eq!(
        names(&Row::SongsFound("one more time".into()).read(&list, &Theirs::default()).cards),
        ["One More Time"]
    );
    assert_eq!(Row::SongsFound("one more time".into()).read(&list, &family).cards, []);
    assert!(!names(&front::artist(&list, &family, &ask(), id(PUNK)).unwrap().songs).contains(&"One More Time"));
    // And from the songs of one that is shown.
    let folder = Folder::new("family");
    let songs = format!("crumpet-songs\t1\t48\n{DISCOVERY}\t2\n1\t1\tHentai Time\t9\t\n1\t2\tAerodynamic\t9\t\n");
    let place =
        Place { files: Mutex::new(vec![("/songs-v1/48.txt.zst", packed(&songs), "one")]), asked: Mutex::default() };
    let shown = |theirs: &Theirs| front::songs(&place, theirs, &folder.ask(), id(DISCOVERY)).unwrap().len();
    assert_eq!((shown(&Theirs::default()), shown(&family)), (2, 1));
}

#[test]
fn an_album_the_list_does_not_have_is_opened_on_the_server() {
    let mut item = discovery();
    item.ids.group = Some(id(PUNK));
    let theirs = Theirs { shelves: vec![shelf(Software::Jellyfin, vec![item])], ..Theirs::default() };
    assert!(matches!(Row::Own.read(&list(), &theirs).cards[0].opens, Opens::Own(_)));
}

/// There is more than one Nirvana: which one a server means that knows no ids is told by
/// their albums.
#[test]
fn two_artists_of_one_name_are_not_both_on_the_server() {
    let list = List::read(&text().replace("Radiohead\t\t", "Daft Punk\t\t")).unwrap();
    let mut album = discovery();
    album.ids = Ids::default();
    let own = |albums: Vec<Item>| {
        let theirs = Theirs { shelves: vec![shelf(Software::Plex, albums)], ..Theirs::default() };
        let cards = Row::Artists.read(&list, &theirs).cards;
        let pages = [RADIO, PUNK].map(|one| front::artist(&list, &theirs, &ask(), id(one)).unwrap().own.len());
        (cards[0].own, cards[1].own, pages)
    };
    assert_eq!(own(vec![album]), (false, true, [0, 1]));
    assert_eq!(own(vec![demo()]), (false, false, [0, 0]));
}

#[test]
fn many_pages_may_ask_for_one_file_at_once() {
    for round in 0..20 {
        let folder = Folder::new(&format!("together-{round}"));
        let place =
            Place { files: Mutex::new(vec![("/music-v1.txt.zst", packed(&text()), "one")]), asked: Mutex::default() };
        std::thread::scope(|scope| {
            let all: Vec<_> =
                (0..4).map(|_| scope.spawn(|| load(&place, &folder.ask()).map(|list| list.day))).collect();
            for one in all {
                assert_eq!(one.join().unwrap().unwrap(), "2026-12-29");
            }
        });
    }
}

/// What is kept is one of the two that came at once, with what is known of that one.
#[test]
fn two_that_are_kept_at_once_do_not_mix() {
    let folder = Folder::new("mix");
    let (file, stamped) = (folder.0.join("list"), folder.0.join("list.json"));
    for _ in 0..40 {
        std::thread::scope(|scope| {
            for letter in ["a", "b", "c", "d"] {
                let (file, stamped) = (&file, &stamped);
                scope.spawn(move || {
                    let stamp = Stamp { etag: Some(letter.into()), ..Stamp::default() };
                    keep(stamped, &stamp, Some((file, letter.repeat(200_000).as_bytes())));
                });
            }
        });
        let stamp: Stamp = serde_json::from_slice(&std::fs::read(&stamped).unwrap()).unwrap();
        assert!(std::fs::read_to_string(&file).unwrap() == stamp.etag.unwrap().repeat(200_000));
    }
}

#[test]
fn a_list_that_cannot_be_kept_is_shown_all_the_same() {
    let folder = Folder::new("full");
    let file = folder.0.join("no-folder");
    std::fs::write(&file, "").unwrap();
    let place =
        Place { files: Mutex::new(vec![("/music-v1.txt.zst", packed(&text()), "one")]), asked: Mutex::default() };
    assert_eq!(load(&place, &Ask { cache: file, ..ask() }).unwrap().day, "2026-12-29");
}

#[test]
fn a_file_that_unpacks_to_more_than_any_list_is_not_one() {
    let small = packed(&"a".repeat(1 << 20));
    assert!(small.len() < 1 << 10);
    assert_eq!(unpack(&small, 5000).unwrap().len(), 5000);
}

#[test]
fn songs_nobody_looked_at_in_months_are_dropped() {
    let folder = Folder::new("forgotten");
    let songs_text = "crumpet-songs\t1\t48\n";
    let place = Place {
        files: Mutex::new(vec![
            ("/songs-v1/48.txt.zst", packed(songs_text), "one"),
            ("/music-v1.txt.zst", packed(&text()), "one"),
        ]),
        asked: Mutex::default(),
    };
    songs(&place, &folder.ask(), id(DISCOVERY)).unwrap();
    load(&place, &folder.ask()).unwrap();
    let there = || std::fs::read_dir(&folder.0).unwrap().count();
    assert_eq!(there(), 4);
    for file in std::fs::read_dir(&folder.0).unwrap() {
        let file = std::fs::File::options().write(true).open(file.unwrap().path()).unwrap();
        file.set_modified(std::time::SystemTime::now() - 2 * FORGOTTEN).unwrap();
    }
    load(&place, &folder.ask()).unwrap();
    assert_eq!(there(), 2);
}

/// Wikidata, Commons and Wikipedia, with what was asked.
struct Wikis(Mutex<Vec<String>>, Option<&'static str>);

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
                "Q5": { "id": "Q5", "claims": { "P18": photo("Older.jpg") } },
                "Q6": { "id": "Q6", "claims": { "P18": photo("Hidden.jpg") } },
            } })
        } else if url.contains("commons.wikimedia.org") {
            // (Both of Wikimedia's: the second is what Commons said on 2026-12-30.)
            let at = "https://upload.wikimedia.org/thumb/x.jpg";
            let small = "https://thumb.wikimedia.org/wikipedia/commons/thumb/6/65/x.jpg/500px-x.jpg?utm_source=x";
            serde_json::json!({ "query": { "pages": [
                picture("File:Punk.jpg", small, "CC BY-SA 4.0"),
                picture("File:Older.jpg", at, "CC0"),
                picture("File:Unknown.jpg", at, ""),
                picture("File:Elsewhere.jpg", "https://upload.wikimedia.org.example.org/x.jpg", "CC0"),
                picture("File:Hidden.jpg", "https://example.org\\\\.wikimedia.org/x.jpg", "CC0"),
            ] } })
        } else if url.contains("de.wikipedia.org/api") {
            serde_json::json!({ "type": "standard", "title": "Daft Punk", "extract": "Ein Duo aus Paris." })
        } else {
            return Err(Error::NotFound(url.into()));
        };
        if let Some(down) = self.1.filter(|down| url.contains(down)) {
            return Err(Error::Network(format!("no answer from {down}")));
        }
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
    let wikis = Wikis(Mutex::default(), None);
    let items: Vec<String> = ["Q1", "Q2", "Q3", "Q4", "Q5", "Q6"].map(String::from).to_vec();
    let found = about::portraits(&wikis, &folder.ask(), &items).unwrap();
    assert_eq!(found.keys().collect::<Vec<_>>(), ["Q1", "Q5"]);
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
    let wikis = Wikis(Mutex::default(), None);
    let of = |item: &str| {
        let list = text().replace("w185828", item);
        List::read(&list).unwrap().artist_by_id(id(PUNK)).unwrap().pages
    };
    let more = about::artist(&wikis, &folder.ask(), &of("w1")).unwrap();
    assert_eq!(more.genres, ["House"]);
    assert_eq!(more.about.unwrap().text, "Ein Duo aus Paris.");
    assert!(more.portrait.is_some());
    // One place that does not answer does not lose the rest.
    for down in ["commons.wikimedia.org", "props=labels&", "de.wikipedia.org"] {
        let folder = Folder::new(&format!("about-{}", down.len()));
        let more = about::artist(&Wikis(Mutex::default(), Some(down)), &folder.ask(), &of("w1")).unwrap();
        let there = (more.portrait.is_some(), !more.genres.is_empty(), more.about.is_some());
        let wanted = ["commons.wikimedia.org", "props=labels&", "de.wikipedia.org"].map(|place| place != down);
        assert_eq!([there.0, there.1, there.2], wanted, "{down}");
    }
    // An album's has no picture: it would be of the cover.
    assert_eq!(about::album(&wikis, &folder.ask(), &of("w1")).unwrap().portrait, None);
    // Of one Wikidata does not have nobody is asked.
    wikis.0.lock().unwrap().clear();
    assert_eq!(about::artist(&wikis, &folder.ask(), &of("x1")).unwrap(), about::More::default());
    assert_eq!(*wikis.0.lock().unwrap(), Vec::<String>::new());
}

/// Neither Wikidata nor Commons takes more than fifty in one question.
#[test]
fn many_photos_are_asked_for_fifty_at_a_time() {
    let folder = Folder::new("many");
    let wikis = Wikis(Mutex::default(), None);
    let items: Vec<String> = (1..=120).map(|number| format!("Q{number}")).collect();
    about::portraits(&wikis, &folder.ask(), &items).unwrap();
    let asked = wikis.0.lock().unwrap();
    let many = |url: &&String| url.split("ids=").nth(1).unwrap().split('&').next().unwrap().split("%7C").count();
    let many: Vec<usize> = asked.iter().filter(|url| url.contains("wbgetentities")).map(|url| many(&url)).collect();
    assert_eq!(many, [50, 50, 20]);
}
