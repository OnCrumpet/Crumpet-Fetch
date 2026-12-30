use super::*;
use crate::error::Error;
use crate::music::Pages;
use std::cell::Cell;
use std::sync::Mutex;

const GROUP: &str = "dd306503-3133-51f8-ad32-b878015dfa0c";
const OTHER: &str = "48edcd5a-418c-52ea-811b-e2d26093a81d";
const SINGER: &str = "8620b698-4a57-5202-9457-861617673396";

fn id(text: &str) -> Id {
    Id::parse(text).unwrap()
}

/// An album of the list.
fn ours(name: &str, by: &str, year: u16) -> Album {
    Album {
        place: 0,
        id: id(GROUP),
        name: name.into(),
        by: by.into(),
        artists: Vec::new(),
        released: if year == 0 { String::new() } else { format!("{year}-02-26") },
        kind: Kind::Album,
        listeners: 1,
        pages: Pages::default(),
    }
}

fn artist(name: &str) -> Artist {
    Artist {
        place: 0,
        id: id(SINGER),
        name: name.into(),
        group: true,
        since: None,
        listeners: 1,
        pages: Pages::default(),
    }
}

/// An album on the server that it knows no id of.
fn theirs(name: &str, by: &str, year: u16) -> Item {
    Item {
        key: format!("{name}{year}").bytes().filter(u8::is_ascii_alphanumeric).map(char::from).collect(),
        name: name.into(),
        by: by.into(),
        year: (year > 0).then_some(year),
        songs: Some(10),
        ..Item::default()
    }
}

fn shelf(albums: Vec<Item>) -> Shelf {
    Shelf {
        software: Software::Jellyfin,
        server: "abc".into(),
        user: "me".into(),
        name: "Home".into(),
        address: "http://nas:8096".into(),
        artists: Vec::new(),
        albums,
        read: 1,
    }
}

/// Is this one album of the server's taken for this one of the list's?
fn same(album: Album, item: Item) -> bool {
    shelf(vec![item]).album(&album).is_some()
}

#[test]
fn an_album_is_known_by_its_id_and_never_by_another_ones() {
    let mut item = theirs("Something else", "Nobody", 1970);
    item.ids.group = Some(id(GROUP));
    item.songs = Some(1);
    assert!(same(ours("Paper Boats", "The Lantern Choir", 2001), item));

    let mut item = theirs("Paper Boats", "The Lantern Choir", 2001);
    item.ids.group = Some(id(OTHER));
    assert!(!same(ours("Paper Boats", "The Lantern Choir", 2001), item));

    // An edition's id is no group's: the list does not have it, so the name decides.
    let mut item = theirs("Paper Boats", "The Lantern Choir", 2001);
    item.ids.release = Some(id(OTHER));
    assert!(same(ours("Paper Boats", "The Lantern Choir", 2001), item));
}

#[test]
fn an_album_is_never_taken_by_its_name_alone() {
    let hits = || {
        let mut hits = ours("Greatest Hits", "Ada Fern", 2011);
        hits.kind = Kind::Compilation;
        hits
    };
    assert!(same(hits(), theirs("Greatest Hits", "Ada Fern", 2011)));
    assert!(!same(hits(), theirs("Greatest Hits", "Tin Harbour", 2011)));
    assert!(!same(hits(), theirs("Greatest Hits", "", 2011)));
    // A second one of theirs, and one that may be either.
    assert!(!same(hits(), theirs("Greatest Hits", "Ada Fern", 2019)));
    assert!(!same(hits(), theirs("Greatest Hits", "Ada Fern", 0)));
    // Nobody said who made ours either.
    assert!(!same(ours("Greatest Hits", "", 2011), theirs("Greatest Hits", "", 2011)));
}

#[test]
fn an_edition_is_the_album_and_another_recording_is_not() {
    for name in [
        "Paper Boats (Remastered)",
        "Paper Boats [Deluxe Edition]",
        "Paper Boats (20th Anniversary Edition) [2021 Remaster]",
        "Paper Boats - Remastered 2021",
        "PAPER BOATS (Collector's Edition)",
        "Paper Boats (Disc 1)",
    ] {
        assert!(
            same(ours("Paper Boats", "The Lantern Choir", 2001), theirs(name, "The Lantern Choir", 2021)),
            "{name}"
        );
    }
    for name in [
        "Paper Boats (Live)",
        "Paper Boats (Lantern's Version)",
        "Paper Boats - Acoustic Version",
        "Paper Boats (Remixes) [Deluxe Edition]",
        "Paper Boats (Deluxe",
        "Paper Boats 2",
        "(Deluxe Edition)",
    ] {
        assert!(
            !same(ours("Paper Boats", "The Lantern Choir", 2001), theirs(name, "The Lantern Choir", 2021)),
            "{name}"
        );
    }
    // The plain one is offered before another edition.
    let both = shelf(vec![
        theirs("Paper Boats (Deluxe Edition)", "The Lantern Choir", 2001),
        theirs("Paper Boats", "The Lantern Choir", 2001),
    ]);
    assert_eq!(both.album(&ours("Paper Boats", "The Lantern Choir", 2001)).unwrap().name, "Paper Boats");
}

#[test]
fn the_year_must_not_speak_against_it() {
    let boats = || ours("Paper Boats", "The Lantern Choir", 2001);
    let there = |year| theirs("Paper Boats", "The Lantern Choir", year);
    // Bought around New Year, a later edition, and nobody knows.
    assert!(
        same(boats(), there(2000))
            && same(boats(), there(2002))
            && same(boats(), there(2021))
            && same(boats(), there(0))
    );
    assert!(same(ours("Paper Boats", "The Lantern Choir", 0), there(1990)));
    // From before it was made.
    assert!(!same(boats(), there(1990)));
}

#[test]
fn of_albums_called_like_the_artist_only_the_years_own_is_meant() {
    let there = shelf(vec![
        theirs("The Lantern Choir", "Lantern Choir", 2008),
        theirs("The Lantern Choir", "The Lantern Choir", 1999),
    ]);
    let find = |year| there.album(&ours("The Lantern Choir", "The Lantern Choir", year)).and_then(|item| item.year);
    assert_eq!((find(1999), find(2008)), (Some(1999), Some(2008)));
    assert_eq!((find(1995), find(2003), find(0)), (None, None, None));
    assert!(!same(ours("Lantern Choir", "Lantern Choir", 1999), theirs("Lantern Choir", "Lantern Choir", 0)));
}

#[test]
fn a_compilation_by_various_artists_needs_its_year() {
    let hits = || ours("Harbour Sounds", "Various Artists", 2005);
    assert!(same(hits(), theirs("Harbour Sounds", "Various Artists", 2005)));
    assert!(
        same(hits(), theirs("Harbour Sounds", "Various", 2005)) && same(hits(), theirs("Harbour Sounds", "VA", 2005))
    );
    assert!(!same(hits(), theirs("Harbour Sounds", "Various Artists", 2009)));
    assert!(!same(hits(), theirs("Harbour Sounds", "Various Artists", 0)));
    assert!(!same(hits(), theirs("Harbour Sounds", "Ada Fern", 2005)));
}

#[test]
fn a_single_is_not_the_album_it_is_from() {
    let there = |songs| Item { songs, ..theirs("Paper Boats", "The Lantern Choir", 2001) };
    let single = || Album { kind: Kind::Single, ..ours("Paper Boats", "The Lantern Choir", 2001) };
    let album = || ours("Paper Boats", "The Lantern Choir", 2001);
    assert!(!same(album(), there(Some(2))) && same(album(), there(Some(3))) && same(album(), there(None)));
    assert!(same(single(), there(Some(2))) && !same(single(), there(Some(10))) && !same(single(), there(None)));
    // As Apple names them.
    let bought = || Item { songs: Some(1), ..theirs("Paper Boats - Single", "The Lantern Choir", 2001) };
    assert!(same(single(), bought()) && !same(album(), Item { songs: Some(5), ..bought() }));
    // Of two that fit, the one with more of it.
    let both = shelf(vec![there(Some(4)), Item { key: "whole".into(), ..there(Some(10)) }]);
    assert_eq!(both.album(&album()).unwrap().key, "whole");
}

#[test]
fn names_are_the_same_however_they_are_written() {
    let by =
        |ours_by: &str, theirs_by: &str| same(ours("Two Rivers", ours_by, 2012), theirs("Two Rivers", theirs_by, 2012));
    assert!(
        by("Ada Fern & Tin Harbour", "Ada Fern and Tin Harbour")
            && by("Ada Fern & Tin Harbour", "Ada Fern, Tin Harbour")
    );
    assert!(by("Ada Fern feat. Tin Harbour", "Ada Fern") && by("Ada Fern", "ADA FERN ft. Tin Harbour"));
    assert!(by("The Lantern Choir", "Lantern Choir") && by("Sölvi Ránsson", "Solvi Ransson"));
    assert!(!by("Ada Fern", "Ada Fernley") && !by("Ada Fern", "Tin Harbour") && !by("Ada Fern", "The"));
    // Names of marks alone are told apart too.
    assert!(same(ours("( )", "!!", 2010), theirs("()", "!!", 2010)));
    assert!(same(ours("+", "!!", 2010), theirs("+ (Deluxe Edition)", "!!", 2010)));
    assert!(!same(ours("( )", "!!", 2010), theirs("+", "!!", 2010)));
    assert!(same(ours("& Oars", "Ada Fern", 2010), theirs("And Oars", "Ada Fern", 2010)));
    assert!(same(ours("Uber Wasser", "Ada Fern", 2010), theirs("Über Wasser", "Ada Fern", 2010)));
    assert!(!same(ours("( )", "!!", 2010), theirs("( )", "??", 2010)));
}

#[test]
fn an_artist_is_known_by_the_id_and_by_name_only_without_one() {
    let one = |name: &str, ids: &[&str]| Item {
        key: format!("k{}", name.len()),
        name: name.into(),
        ids: Ids { artists: ids.iter().map(|text| id(text)).collect(), ..Ids::default() },
        ..Item::default()
    };
    let find = |items: Vec<Item>, name: &str| {
        Shelf { artists: items, ..shelf(Vec::new()) }.artist(&artist(name)).map(|item| item.name.clone())
    };
    let there = || vec![one("Lantern Choir", &[]), one("Der Laternenchor", &[SINGER])];
    assert_eq!(find(there(), "The Lantern Choir").as_deref(), Some("Der Laternenchor"));
    assert_eq!(find(vec![one("Lantern Choir", &[])], "The Lantern Choir").as_deref(), Some("Lantern Choir"));
    assert_eq!(find(vec![one("The Lantern Choir", &[OTHER])], "The Lantern Choir"), None);
    assert_eq!(find(vec![one("??", &[])], "!!"), None);
}

/// A server of `many` albums, which sends no more than `at_once` of them.
struct Many {
    many: usize,
    at_once: usize,
    /// What it says of how many there are.
    counts: fn(usize) -> Option<usize>,
    asked: Mutex<Vec<String>>,
}

fn number(url: &str, name: &str) -> usize {
    let rest = url.split_once(name).unwrap().1;
    rest.split('&').next().unwrap().parse().unwrap()
}

impl Http for Many {
    fn get(&self, _: &str) -> Result<String> {
        unreachable!()
    }
    fn get_signed(&self, url: &str, _: &str) -> Result<String> {
        self.asked.lock().unwrap().push(url.to_string());
        let many = if url.contains("MusicAlbum") { self.many } else { 0 };
        let (start, limit) = (number(url, "StartIndex="), number(url, "&Limit="));
        let items: Vec<_> = (start..many.min(start + limit.min(self.at_once)))
            .map(|at| serde_json::json!({ "Id": format!("a{at}"), "Name": format!("Row {at}"), "Type": "MusicAlbum" }))
            .collect();
        let mut answer = serde_json::json!({ "Items": items });
        if let Some(all) = (self.counts)(many) {
            answer["TotalRecordCount"] = all.into();
        }
        Ok(answer.to_string())
    }
    fn download(&self, _: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        unreachable!()
    }
}

fn server(software: Software) -> Server {
    Server {
        software,
        id: "abc".into(),
        name: "Home".into(),
        address: "http://nas:8096".into(),
        user: "me".into(),
        who: "Me".into(),
        token: "s3cr3tkey".into(),
        device: "device".into(),
    }
}

#[test]
fn a_large_library_comes_whole_in_pages() {
    let read_from = |many, at_once, counts: fn(usize) -> Option<usize>| {
        let http = Many { many, at_once, counts, asked: Mutex::default() };
        let shelf = read(&http, &server(Software::Jellyfin)).unwrap();
        (shelf.albums.len(), http.asked.into_inner().unwrap().len())
    };
    // (One question is for the artists.)
    assert_eq!(read_from(1200, 500, Some), (1200, 1 + 3));
    assert_eq!(read_from(1000, 500, Some), (1000, 1 + 2));
    // A server that sends fewer at once than it was asked for.
    assert_eq!(read_from(450, 100, Some), (450, 1 + 5));
    // One that does not count, and one that says nought instead.
    assert_eq!(read_from(1200, 500, |_| None), (1200, 1 + 3));
    assert_eq!(read_from(1200, 500, |_| Some(0)), (1200, 1 + 3));
    assert_eq!(read_from(0, 500, Some), (0, 2));
}

#[test]
fn a_server_that_sends_the_same_page_again_and_again_is_not_asked_for_ever() {
    let asked = Cell::new(0);
    let found = whole(|_| {
        asked.set(asked.get() + 1);
        let items = (0..500).map(|at| theirs(&format!("Row {at}"), "Ada Fern", 2001)).collect();
        Ok(Page { items, sent: 500, all: Some(1_000_000) })
    });
    assert_eq!((found.unwrap().len(), asked.get()), (500, 2));
}

/// Answers by what is in the address, or fails as told.
struct Said(Vec<(&'static str, &'static str)>, fn(&str) -> Error);

impl Http for Said {
    fn get(&self, _: &str) -> Result<String> {
        unreachable!()
    }
    fn get_signed(&self, url: &str, _: &str) -> Result<String> {
        let found = self.0.iter().find(|(part, _)| url.contains(part));
        found.map(|(_, answer)| answer.to_string()).ok_or_else(|| (self.1)(url))
    }
    fn get_private(&self, url: &str) -> Result<String> {
        self.get_signed(url, "")
    }
    fn get_with_key(&self, url: &str, _: &str, _: &str) -> Result<String> {
        self.get_signed(url, "")
    }
    fn download(&self, _: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        unreachable!()
    }
}

#[test]
fn what_goes_wrong_is_told_without_the_key() {
    let fails: [fn(&str) -> Error; 4] = [
        |url| Error::Network(format!("{url} timed out")),
        |url| Error::Status { code: 500, url: url.into() },
        |url| Error::Status { code: 401, url: url.into() },
        |url| Error::Parse(format!("{url} is odd")),
    ];
    for software in Software::ALL {
        for fail in fails {
            let e = read(&Said(Vec::new(), fail), &server(software)).unwrap_err();
            let told = format!("{e} {e:?} {:?}", e.told("Music"));
            assert!(!told.contains("s3cr3tkey"), "{told}");
            assert!(told.contains("Home") || told.contains("nas"), "{told}");
        }
    }
    let gone = read(&Said(Vec::new(), fails[0]), &server(Software::Plex)).unwrap_err();
    assert_eq!(gone.to_string(), "Home could not be reached. It may be off, or on another network.");
}

/// The names, who by, years, songs and pictures of what was read, one line each.
fn lines(items: &[Item]) -> Vec<String> {
    let line = |item: &Item| {
        let (year, songs) = (item.year.unwrap_or_default(), item.songs.unwrap_or_default());
        format!("{} {}|{}|{year}|{songs}|{}", item.key, item.name, item.by, item.pictured)
    };
    items.iter().map(line).collect()
}

/// [The shape is Jellyfin's own description of its answers, not a recorded one.]
#[test]
fn jellyfins_answer_is_read() {
    let http = Said(
        vec![
            (
                "/Artists/AlbumArtists?UserId=me&",
                r#"{"Items":[
                {"Name":"The Lantern Choir","Id":"a1","Type":"MusicArtist","ImageTags":{},
                 "ProviderIds":{"MusicBrainzArtist":"8620b698-4a57-5202-9457-861617673396"}},
                {"Name":"Ada Fern","Id":"a2","Type":"MusicArtist"}],"TotalRecordCount":2,"StartIndex":0}"#,
            ),
            (
                "/Users/me/Items?Recursive=true&IncludeItemTypes=MusicAlbum&",
                r#"{"Items":[
                {"Name":"Paper Boats","Id":"b1","Type":"MusicAlbum","ProductionYear":2001,"ChildCount":10,
                 "AlbumArtist":"The Lantern Choir","AlbumArtists":[{"Name":"The Lantern Choir","Id":"a1"}],
                 "ImageTags":{"Primary":"77"},"ProviderIds":{
                   "MusicBrainzAlbum":"48edcd5a-418c-52ea-811b-e2d26093a81d",
                   "MusicBrainzAlbumArtist":"8620b698-4a57-5202-9457-861617673396/48edcd5a-418c-52ea-811b-e2d26093a81d",
                   "MusicBrainzReleaseGroup":"dd306503-3133-51f8-ad32-b878015dfa0c"}},
                {"Name":17,"Id":"b2"},
                {"Name":"Not a key","Id":"../x"},
                {"Name":"Two Rivers","Id":"b3","AlbumArtists":[{"Name":"Ada Fern"},{"Name":"Tin Harbour"}],
                 "ImageTags":null,"ProviderIds":null},
                {"Name":"Loose Tape","Id":"b4","AlbumArtists":[]}],"TotalRecordCount":5,"StartIndex":0}"#,
            ),
        ],
        |url| Error::Network(url.into()),
    );
    let shelf = read(&http, &server(Software::Jellyfin)).unwrap();
    assert_eq!(lines(&shelf.artists), ["a1 The Lantern Choir||0|0|false", "a2 Ada Fern||0|0|false"]);
    assert_eq!(
        lines(&shelf.albums),
        [
            "b1 Paper Boats|The Lantern Choir|2001|10|true",
            "b3 Two Rivers|Ada Fern, Tin Harbour|0|0|false",
            "b4 Loose Tape||0|0|false"
        ]
    );
    assert_eq!(shelf.artists[0].ids.artists, [id(SINGER)]);
    let ids = Ids { group: Some(id(GROUP)), release: Some(id(OTHER)), artists: vec![id(SINGER), id(OTHER)] };
    assert_eq!(shelf.albums[0].ids, ids);
    let cover = shelf.cover(&shelf.albums[0]);
    assert_eq!(cover.as_deref(), Some("http://nas:8096/Items/b1/Images/Primary?maxWidth=400"));
    assert_eq!(shelf.cover(&shelf.albums[1]), None);
    assert_eq!(shelf.link(&shelf.albums[0]), "http://nas:8096/web/#/details?id=b1&serverId=abc");
}

/// [The shape is that of Plex's movies, which were read from a real one; not recorded.]
#[test]
fn plexs_answer_is_read_and_its_id_is_an_editions() {
    let http = Said(
        vec![
            (
                "/library/sections?",
                r#"{"MediaContainer":{"Directory":[{"key":"1","type":"movie"},{"key":"2","type":"artist"}]}}"#,
            ),
            (
                "/library/sections/2/all?type=8&",
                r#"{"MediaContainer":{"size":1,"totalSize":1,"Metadata":[{"ratingKey":"10","title":"The Lantern Choir",
                "Guid":[{"id":"mbid://8620b698-4a57-5202-9457-861617673396"}]}]}}"#,
            ),
            (
                "/library/sections/2/all?type=9&",
                r#"{"MediaContainer":{"size":1,"totalSize":1,"Metadata":[{"ratingKey":"11","title":"Paper Boats",
                "parentTitle":"The Lantern Choir","year":2001,"leafCount":10,
                "Guid":[{"id":"mbid://48edcd5a-418c-52ea-811b-e2d26093a81d"}]}]}}"#,
            ),
        ],
        |url| Error::Network(url.into()),
    );
    let shelf = read(&http, &server(Software::Plex)).unwrap();
    assert_eq!(lines(&shelf.artists), ["10 The Lantern Choir||0|0|false"]);
    assert_eq!(lines(&shelf.albums), ["11 Paper Boats|The Lantern Choir|2001|10|false"]);
    assert_eq!(shelf.artists[0].ids.artists, [id(SINGER)]);
    assert_eq!(shelf.albums[0].ids, Ids { release: Some(id(OTHER)), ..Ids::default() });
    // So the album is found by its name, whatever that id is.
    assert!(shelf.album(&ours("Paper Boats", "The Lantern Choir", 2001)).is_some());

    // A server with movies alone is asked for nothing more, and has no music.
    let films = r#"{"MediaContainer":{"Directory":[{"key":"1","type":"movie"}]}}"#;
    let http = Said(vec![("/library/sections?", films)], |url| Error::Network(url.into()));
    let shelf = read(&http, &server(Software::Plex)).unwrap();
    assert_eq!((shelf.artists.len(), shelf.albums.len()), (0, 0));
}

/// [The shape is OpenSubsonic's own description of its answers, not a recorded one.]
#[test]
fn an_opensubsonic_servers_answer_is_read() {
    let http = Said(
        vec![
            (
                "/rest/getArtists.view?",
                r#"{"subsonic-response":{"status":"ok","version":"1.16.1","artists":{"ignoredArticles":"The",
                "index":[{"name":"A","artist":[{"id":"r2","name":"Ada Fern","albumCount":2}]},
                {"name":"L","artist":[{"id":"r1","name":"The Lantern Choir","coverArt":"ar-r1",
                 "musicBrainzId":"8620b698-4a57-5202-9457-861617673396"}]}]}}}"#,
            ),
            (
                "&offset=0&",
                r#"{"subsonic-response":{"status":"ok","version":"1.16.1","albumList2":{"album":[
                {"id":"m1","name":"Paper Boats","artist":"The Lantern Choir","year":2021,"songCount":10,
                 "musicBrainzId":"48edcd5a-418c-52ea-811b-e2d26093a81d","originalReleaseDate":{"year":2001,"month":2}},
                {"id":"m2_x.7","name":"Two Rivers","artist":"Ada Fern","displayArtist":"Ada Fern & Tin Harbour",
                 "year":0,"songCount":5,"musicBrainzId":"","originalReleaseDate":{}}]}}}"#,
            ),
            ("&offset=2&", r#"{"subsonic-response":{"status":"ok","version":"1.16.1","albumList2":{}}}"#),
        ],
        |url| Error::Network(url.into()),
    );
    let shelf = read(&http, &server(Software::Subsonic)).unwrap();
    assert_eq!(lines(&shelf.artists), ["r2 Ada Fern||0|0|false", "r1 The Lantern Choir||0|0|false"]);
    assert_eq!(shelf.artists[1].ids.artists, [id(SINGER)]);
    assert_eq!(
        lines(&shelf.albums),
        ["m1 Paper Boats|The Lantern Choir|2001|10|false", "m2_x.7 Two Rivers|Ada Fern & Tin Harbour|0|5|false"]
    );
    assert_eq!(shelf.albums[0].ids, Ids { release: Some(id(OTHER)), ..Ids::default() });
    // Only Navidrome's own pages are known.
    assert_eq!(shelf.link(&shelf.albums[0]), "http://nas:8096");
    let shelf = Shelf { server: format!("{NAVIDROME}1"), ..shelf };
    assert_eq!(shelf.link(&shelf.albums[0]), "http://nas:8096/app/#/album/m1/show");
    assert_eq!(shelf.link(&shelf.artists[1]), "http://nas:8096/app/#/artist/r1/show");
}

fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("crumpet-music-shelf-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    folder
}

#[test]
fn the_list_is_kept_beside_the_movies_and_forgotten_alone() {
    let folder = folder("kept");
    let server = server(Software::Jellyfin);
    let movies = crate::watch::shelf::Shelf {
        software: server.software,
        server: server.id.clone(),
        user: server.user.clone(),
        name: server.name.clone(),
        address: server.address.clone(),
        items: Vec::new(),
        read: 1,
    };
    let mut item = theirs("Paper Boats", "The Lantern Choir", 2001);
    item.ids = Ids { group: Some(id(GROUP)), release: Some(id(OTHER)), artists: vec![id(SINGER)] };
    let music = shelf(vec![item, theirs("No Year", "", 0)]);
    movies.keep(&folder).unwrap();
    music.keep(&folder).unwrap();
    assert_eq!(Shelf::kept(&folder, &server).as_ref(), Some(&music));
    assert_eq!(crate::watch::shelf::Shelf::kept(&folder, &server).as_ref(), Some(&movies));
    // Another account on the same server has another list.
    assert_eq!(Shelf::kept(&folder, &Server { user: "you".into(), ..server.clone() }), None);

    Shelf::forget(&folder, &server).unwrap();
    assert_eq!(Shelf::kept(&folder, &server), None);
    assert!(crate::watch::shelf::Shelf::kept(&folder, &server).is_some());
    Shelf::forget(&folder, &server).unwrap();
    std::fs::remove_dir_all(&folder).unwrap();
}

/// Each kind of server, asked once, with these albums as its answer.
struct Says(serde_json::Value);

impl Http for Says {
    fn get(&self, _: &str) -> Result<String> {
        unreachable!()
    }
    fn get_private(&self, url: &str) -> Result<String> {
        let first = url.contains("getArtists") || url.contains("offset=0");
        let empty = serde_json::json!({ "subsonic-response": { "status": "ok", "albumList2": {} } });
        Ok(if first { &self.0 } else { &empty }.to_string())
    }
    fn get_signed(&self, _: &str, _: &str) -> Result<String> {
        Ok(self.0.to_string())
    }
    fn download(&self, _: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        unreachable!()
    }
}

/// What was read before is not replaced by "there is nothing" where nothing was understood.
#[test]
fn an_answer_that_cannot_be_read_is_not_an_empty_library() {
    use serde_json::json;
    let ok = |mut inside: serde_json::Value| {
        inside["status"] = "ok".into();
        Says(json!({ "subsonic-response": inside }))
    };
    let subsonic = |says: &Says| read(says, &server(Software::Subsonic));
    let none = json!({ "artists": {}, "albumList2": {} });
    assert_eq!(subsonic(&ok(none)).unwrap().albums, []);
    for odd in [
        json!({}),
        json!({ "artists": {} }),
        json!({ "artists": {}, "albumList2": { "album": [{ "title": "?" }] } }),
        json!({ "artists": { "index": [{ "artist": [{ "title": "?" }] }] }, "albumList2": {} }),
    ] {
        let e = subsonic(&ok(odd.clone())).unwrap_err().to_string();
        assert!(e.contains("did not answer as it should"), "{odd} gave {e}");
    }
    let e = read(&Says(json!({ "Items": [{ "Title": "?" }] })), &server(Software::Jellyfin)).unwrap_err();
    assert!(e.to_string().contains("did not answer as it should"), "{e}");
    // Numbers as keys, and one instead of a list of one, are how some write it.
    let one = json!({
        "artists": { "index": { "name": "A", "artist": { "id": 7, "name": "Ada Fern" } } },
        "albumList2": { "album": { "id": 12, "name": "Loose Tape", "artist": "Ada Fern", "year": 2003, "songCount": 4 } },
    });
    let found = subsonic(&ok(one)).unwrap();
    assert_eq!((found.artists[0].key.as_str(), found.albums[0].key.as_str()), ("7", "12"));
}

#[test]
fn a_number_that_makes_no_sense_does_not_lose_the_album() {
    use serde_json::json;
    for (year, songs) in [(json!(20010226), json!(-1)), (json!(-1), json!("many")), (json!(null), json!(4.5))] {
        let album = json!({ "id": "a", "name": "Loose Tape", "year": year, "songCount": songs });
        let says =
            json!({ "subsonic-response": { "status": "ok", "artists": {}, "albumList2": { "album": [album] } } });
        let found = read(&Says(says), &server(Software::Subsonic)).unwrap().albums;
        assert_eq!((found.len(), found[0].year, found[0].songs), (1, None, None));
        let album = json!({ "Id": "a", "Name": "Loose Tape", "ProductionYear": year, "ChildCount": songs });
        let found = read(&Says(json!({ "Items": [album] })), &server(Software::Emby)).unwrap().albums;
        assert_eq!((found.len(), found[0].year, found[0].songs), (1, None, None));
    }
}

/// A Plex server with 1,200 albums, of which the second page is of a kind nobody knows.
struct Plex {
    odd: bool,
}

impl Http for Plex {
    fn get(&self, _: &str) -> Result<String> {
        unreachable!()
    }
    fn get_signed(&self, url: &str, _: &str) -> Result<String> {
        if url.contains("/library/sections?") {
            return Ok(r#"{"MediaContainer":{"Directory":[{"key":"2","type":"artist"}]}}"#.into());
        }
        let many = if url.contains("type=9&") { 1200 } else { 0 };
        let start = number(url, "X-Plex-Container-Start=");
        let key = |at: usize| if self.odd && at / 500 == 1 { "number" } else { "ratingKey" };
        let one = |at: usize| serde_json::json!({ key(at): at.to_string(), "title": format!("Row {at}") });
        let all: Vec<_> = (start..many.min(start + 500)).map(one).collect();
        Ok(serde_json::json!({ "MediaContainer": { "totalSize": many, "Metadata": all } }).to_string())
    }
    fn get_with_key(&self, url: &str, _: &str, _: &str) -> Result<String> {
        self.get_signed(url, "")
    }
    fn download(&self, _: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        unreachable!()
    }
}

#[test]
fn a_plex_library_comes_whole_too_and_past_a_page_that_cannot_be_read() {
    let many = |odd| read(&Plex { odd }, &server(Software::Plex)).unwrap().albums.len();
    assert_eq!((many(false), many(true)), (1200, 700));
}

#[test]
fn each_servers_own_page_is_opened() {
    let item = theirs("a", "b", 2001);
    let at = |software| Shelf { software, ..shelf(vec![]) }.link(&item);
    assert_eq!(at(Software::Emby), "http://nas:8096/web/index.html#!/item?id=a2001&serverId=abc");
    assert!(at(Software::Plex).ends_with("/server/abc/details?key=%2Flibrary%2Fmetadata%2Fa2001"));
}

#[test]
fn of_two_editions_with_the_albums_id_the_fuller_one_is_offered() {
    let one = |key: &str, songs| {
        let ids = Ids { group: Some(id(GROUP)), ..Ids::default() };
        Item { key: key.into(), songs: Some(songs), ids, ..theirs("a", "b", 2001) }
    };
    let shelf = shelf(vec![one("all", 12), one("few", 2)]);
    assert_eq!(shelf.album(&ours("a", "b", 2001)).unwrap().key, "all");
}

#[test]
fn names_are_the_same_whichever_way_their_marks_are_written() {
    for (one, other) in [("がらくた", "か\u{3099}らくた"), ("Élan", "E\u{301}lan"), ("ÁÐUR", "a\u{301}ður")]
    {
        assert!(same(ours(one, "Ada Fern", 2001), theirs(other, "Ada Fern", 2001)), "{one}");
    }
    // The last year there is.
    assert!(!same(ours("a", "Ada Fern", 65535), theirs("a", "Ada Fern", 2001)));
    assert!(same(ours("a", "Ada Fern", 65535), theirs("a", "Ada Fern", 65535)));
}
