//! Radio and podcasts, without the internet: what a directory, a feed and a server might say.

use super::feed::Episode;
use super::podcasts::{self, List, Show};
use super::radio::{self, Station};
use super::stream::{self, Codec, Heard};
use super::*;
use crate::error::Error;
use std::collections::HashMap;
use std::io::{Cursor, Read, Write};
use std::path::Path;
use std::sync::{Arc, Mutex};

/// A made-up internet: what each address answers with, and what was asked.
#[derive(Default)]
struct Air {
    answers: Mutex<HashMap<String, Vec<Answer>>>,
    asked: Mutex<Vec<String>>,
    /// There is no connection.
    offline: bool,
}

#[derive(Clone, Default)]
struct Answer {
    kind: &'static str,
    bytes: Vec<u8>,
    names_every: Option<usize>,
}

impl Air {
    fn with(self, url: &str, kind: &'static str, bytes: impl AsRef<[u8]>) -> Air {
        self.names(url, kind, bytes, None)
    }

    fn names(self, url: &str, kind: &'static str, bytes: impl AsRef<[u8]>, names_every: Option<usize>) -> Air {
        let answer = Answer { kind, bytes: bytes.as_ref().to_vec(), names_every };
        self.answers.lock().unwrap().entry(url.into()).or_default().push(answer);
        self
    }

    /// Each answer an address has once, and the last again and again.
    fn answer(&self, url: &str) -> Result<Answer> {
        self.asked.lock().unwrap().push(url.to_string());
        let mut answers = self.answers.lock().unwrap();
        let left = answers.get_mut(url).ok_or_else(|| Error::NotFound(url.to_string()))?;
        Ok(if left.len() > 1 { left.remove(0) } else { left[0].clone() })
    }

    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }
}

impl Http for Air {
    fn get(&self, url: &str) -> Result<String> {
        Ok(String::from_utf8(self.answer(url)?.bytes).unwrap())
    }

    fn get_only_now(&self, url: &str, fits: &dyn Fn(&str) -> bool, _: u64) -> Result<Vec<u8>> {
        assert!(fits(url), "{url} was asked, which does not fit");
        Ok(self.answer(url)?.bytes)
    }

    fn listen(&self, url: &str, fits: &dyn Fn(&str) -> bool, from: u64, _: bool) -> Result<Heard> {
        assert!(fits(url), "{url} was asked, which does not fit");
        if self.offline {
            return Err(Error::Network("offline".into()));
        }
        let answer = self.answer(url)?;
        Ok(Heard {
            landed: url.into(),
            content_type: answer.kind.into(),
            length: None,
            from,
            names_every: answer.names_every,
            body: Box::new(Cursor::new(answer.bytes[from as usize..].to_vec())),
        })
    }

    fn is_there(&self, _: &str) -> bool {
        !self.offline
    }

    fn download(
        &self,
        url: &str,
        dest: &std::path::Path,
        progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
    ) -> Result<String> {
        let bytes = self.answer(url)?.bytes;
        if !progress(0, Some(bytes.len() as u64)) {
            return Err(Error::Cancelled);
        }
        std::fs::write(dest, bytes)?;
        Ok(String::new())
    }
}

/// A folder of a test's own, gone when it ends.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Folder {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let number = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let folder = std::env::temp_dir().join(format!("crumpet-listen-{}-{number}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        Folder(folder)
    }

    fn path(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn ask(folder: &Folder) -> Ask {
    Ask { language: "en".into(), country: "CA".into(), cache: folder.path().join("listen"), ..Ask::default() }
}

fn family(mut ask: Ask) -> Ask {
    ask.policy.family_mode = true;
    ask
}

// ---- Radio ----

const DE1: &str = "https://de1.api.radio-browser.info";
const SERVERS: &str = r#"[{"ip":"1.2.3.4","name":"de1.api.radio-browser.info"},
    {"ip":"1.2.3.4","name":"evil.example"},{"ip":"1.2.3.4","name":"a/b.api.radio-browser.info"}]"#;
const TOP: &str = "/json/stations/search?hidebroken=true&order=clickcount&reverse=true&limit=61&offset=0";

fn entry(n: u32, more: &str) -> String {
    format!(
        r#"{{"stationuuid":"00000000-0000-0000-0000-{n:012}","url":"https://s{n}.example/live","name":"Station {n}"{more}}}"#
    )
}

#[test]
fn stations_are_read_and_what_cannot_be_played_is_left_out() {
    let list = [
        entry(
            1,
            r#","homepage":"http://one.example/","favicon":"http://one.example/i.png","tags":"Smooth  Jazz,,news","countrycode":"ca","codec":"MP3","bitrate":128000"#,
        ),
        entry(2, r#","codec":"H.264""#),
        entry(3, r#","name":null"#).replace(r#""name":"Station 3","#, ""),
        r#"{"stationuuid":"../../x","url":"https://a.example/","name":"Not an id"}"#.into(),
        entry(4, "").replace("https://s4.example", "http://192.168.1.1"),
        entry(5, "").replace("https://s5.example", "http://user:pass@s5.example"),
        r#""not a station""#.into(),
        entry(6, r#","countrycode":"CA""#).replace("Station 6", "  station 1 "),
        entry(7, r#","favicon":"http://10.0.0.1/i.png","bitrate":null"#).replace("s7.example", "s7.example:8000"),
    ];
    let air = Air::default().with("https://all.api.radio-browser.info/json/servers", "", SERVERS).with(
        &format!("{DE1}{TOP}"),
        "",
        format!("[{}]", list.join(",")),
    );
    let folder = Folder::new();
    let page = radio::stations(&air, &ask(&folder), &radio::Wanted::default()).unwrap();
    assert!(!page.more);
    assert_eq!(
        page.stations[0],
        Station {
            id: "00000000-0000-0000-0000-000000000001".into(),
            name: "Station 1".into(),
            address: "https://s1.example/live".into(),
            site: Some("https://one.example/".into()),
            picture: Some("https://one.example/i.png".into()),
            tags: vec!["smooth jazz".into(), "news".into()],
            country: "CA".into(),
            bitrate: Some(128),
        }
    );
    // (One with a port is fine. A picture at home is not asked for.)
    let rest: Vec<_> = page.stations[1..].iter().map(|s| (s.name.as_str(), &s.picture, s.bitrate)).collect();
    assert_eq!(rest, [("Station 7", &None, None)]);
}

#[test]
fn stations_are_asked_for_by_words_kind_and_country_and_what_is_for_adults_is_left_out() {
    let path =
        format!("{TOP}&name=caf%C3%A9%20noir&tagExact=true&tag=hip%20hop&countrycode=FR").replace("set=0", "set=60");
    let list = format!("[{},{}]", entry(1, r#","tags":"porn""#), entry(2, ""));
    let air = Air::default().with("https://all.api.radio-browser.info/json/servers", "", SERVERS).with(
        &format!("{DE1}{path}"),
        "",
        list,
    );
    let folder = Folder::new();
    let wanted = radio::Wanted {
        words: " café  noir".into(),
        kind: Some("Hip Hop".into()),
        country: Some("fr".into()),
        page: 1,
    };
    assert_eq!(radio::stations(&air, &ask(&folder), &wanted).unwrap().stations.len(), 2);
    let page = radio::stations(&air, &family(ask(&folder)), &wanted).unwrap();
    assert_eq!(page.stations.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["Station 2"]);
}

#[test]
fn another_server_is_asked_where_one_is_down_and_none_that_is_not_the_directorys() {
    let any = "https://all.api.radio-browser.info";
    let air = Air::default().with(&format!("{any}/json/servers"), "", SERVERS).with(
        &format!("{any}{TOP}"),
        "",
        format!("[{}]", entry(1, "")),
    );
    let folder = Folder::new();
    let page = radio::stations(&air, &ask(&folder), &radio::Wanted::default()).unwrap();
    assert_eq!(page.stations.len(), 1);
    assert_eq!(air.asked(), [format!("{any}/json/servers"), format!("{DE1}{TOP}"), format!("{any}{TOP}")]);
    // What was played is said to one of them, and only for an id.
    radio::played(&air, &ask(&folder), &page.stations[0]);
    radio::played(&air, &ask(&folder), &Station { id: "x/../y".into(), ..Station::default() });
    let last = format!("{DE1}/json/url/00000000-0000-0000-0000-000000000001");
    assert_eq!((air.asked().len(), air.asked().last()), (4, Some(&last)));
}

// ---- The list of podcasts ----

const LIST: &str = "crumpet podcasts 1 2026-12-26\n\
    1\t5\ten\t\tn\tThe Morning News\tCity Radio\thttps://a.example/feed\thttp://a.example/p.jpg\tAll of it.\n\
    2\t900\tfr-fr\te\tcq\tLes Grosses Têtes\tRTL\thttp://b.example/feed\t\tRires\tand a field of tomorrow\n\
    3\t700\ten-us\t\th\tHistory's News\tAda B.\thttps://c.example:8080/feed\t\t\n\
    4\tmany\ten\t\t\tNo standing\tX\thttps://d.example/\t\t\n\
    5\t1\ten\t\t\tAt home\tX\thttps://192.168.0.2/\t\t\n\
    6\t2\ten\t\t\tcut short\n\
    7\t700\ten\t\th\tNews\tNobody\thttps://e.example/feed\t\tHot porn talk\n";

fn packed(text: &str) -> Vec<u8> {
    let mut packed = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    packed.write_all(text.as_bytes()).unwrap();
    packed.finish().unwrap()
}

fn titles(shows: &[Show]) -> Vec<&str> {
    shows.iter().map(|show| show.title.as_str()).collect()
}

#[test]
fn a_list_of_podcasts_is_read_the_best_known_first() {
    let list = List::read(&packed(LIST)[..]).unwrap();
    assert_eq!((list.made.as_str(), list.len()), ("2026-12-26", 4));
    assert_eq!(list.languages(), [("en".to_string(), 3), ("fr".to_string(), 1)]);
    let folder = Folder::new();
    let (all, more) = list.find(&ask(&folder), &podcasts::Wanted::default(), 0, 3);
    assert_eq!(titles(&all), ["Les Grosses Têtes", "History's News", "News"]);
    assert!(more);
    assert_eq!(
        all[0],
        Show {
            feed: "https://b.example/feed".into(),
            title: "Les Grosses Têtes".into(),
            author: "RTL".into(),
            about: "Rires".into(),
            language: "fr-fr".into(),
            kinds: "c".into(),
            explicit: true,
            standing: 900,
            picture: None,
        }
    );
    let (last, more) = list.find(&ask(&folder), &podcasts::Wanted::default(), 3, 3);
    assert_eq!((titles(&last), more), (vec!["The Morning News"], false));
    assert_eq!(last[0].picture.as_deref(), Some("https://a.example/p.jpg"));
}

#[test]
fn a_podcast_is_found_however_its_letters_are_written() {
    let titles = ["İstanbul Sohbetleri", "NHK ジャーナル", "Ещё раз", "Straße", "!!!", "E\u{301}cho"];
    let line = |(n, title): (usize, &&str)| format!("{n}\t1\ten\t\tn\t{title}\t\thttps://a.example/{n}\t\t\n");
    let text = "crumpet podcasts 1 2026-12-26\n".to_string() + &titles.iter().enumerate().map(line).collect::<String>();
    let list = List::read(&packed(&text)[..]).unwrap();
    let ask = ask(&Folder::new());
    for (words, at) in [("istanbul", 0), ("ＮＨＫ", 1), ("еще", 2), ("strasse", 3), ("!!!", 4), ("écho", 5)] {
        let wanted = podcasts::Wanted { words: words.into(), ..Default::default() };
        let found: Vec<_> = list.find(&ask, &wanted, 0, 9).0.into_iter().map(|show| show.title).collect();
        assert_eq!(found, [titles[at]], "{words}");
    }
}

#[test]
fn a_podcast_is_found_by_its_title_or_makers_the_nearest_first() {
    let list = List::read(&packed(LIST)[..]).unwrap();
    let folder = Folder::new();
    let ask = ask(&folder);
    let find = |ask: &Ask, words: &str, kind, language: Option<&str>| {
        let wanted = podcasts::Wanted { words: words.into(), kind, language: language.map(Into::into) };
        list.find(ask, &wanted, 0, 9).0.into_iter().map(|show| show.title).collect::<Vec<_>>()
    };
    assert_eq!(find(&ask, "news", None, None), ["News", "History's News", "The Morning News"]);
    assert_eq!(find(&ask, "grosses TETES", None, None), ["Les Grosses Têtes"]);
    assert_eq!(find(&ask, "historys", None, None), ["History's News"]);
    assert_eq!(find(&ask, "ada news", None, None), ["History's News"]);
    assert_eq!(find(&ask, "news nowhere", None, None), [""; 0]);
    assert_eq!(find(&ask, "", Some('h'), Some("en-GB")), ["History's News", "News"]);
    assert_eq!(find(&ask, "", None, Some("fr")), ["Les Grosses Têtes"]);
    // Neither what calls itself explicit nor what says so in its words.
    assert_eq!(find(&family(ask), "", None, None), ["History's News", "The Morning News"]);
}

#[test]
fn a_list_that_is_none_or_broke_off_is_no_list() {
    let whole = packed(LIST);
    assert!(List::read(&whole[..whole.len() - 12]).is_err());
    assert!(List::read(&packed("crumpet podcasts 10 2026-12-26\n")[..]).is_err());
    assert!(List::read(&b"<html>Not found</html>"[..]).is_err());
    assert!(List::read(&packed("")[..]).is_err());
}

#[test]
fn the_list_is_fetched_once_a_week_and_an_old_one_is_kept_where_the_new_is_no_good() {
    let folder = Folder::new();
    let file = folder.path().join("new/podcasts.gz");
    let newer = LIST.replace("2026-12-26", "2027-01-02");
    let air = Air::default()
        .with("https://x.example/l", "", packed(LIST))
        .with("https://x.example/l", "", "nonsense")
        .with("https://x.example/l", "", packed(&newer));
    let fetch = || podcasts::fetch(&air, "https://x.example/l", &file, &mut |_, _| true).map(|list| list.made);
    let age = |days: u64| {
        let then = std::time::SystemTime::now() - Duration::from_secs(days * 24 * 60 * 60);
        std::fs::File::options().write(true).open(&file).unwrap().set_modified(then).unwrap();
    };
    assert_eq!(fetch().unwrap(), "2026-12-26");
    age(6);
    assert_eq!((fetch().unwrap().as_str(), air.asked().len()), ("2026-12-26", 1), "it is young enough");
    age(8);
    assert_eq!((fetch().unwrap().as_str(), air.asked().len()), ("2026-12-26", 2), "the new one is no list");
    assert_eq!(fetch().unwrap(), "2027-01-02");
    assert_eq!(std::fs::read_dir(folder.path().join("new")).unwrap().count(), 1, "nothing is left behind");
    // One that is far too large is not fetched to its end, and stopping stops.
    let none = folder.path().join("none.gz");
    let stopped = podcasts::fetch(&air, "https://x.example/l", &none, &mut |_, _| false);
    assert!(matches!(stopped, Err(Error::Cancelled)) && !none.exists());
}

// ---- A show's feed ----

const FEED: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:itunes="http://www.itunes.com/dtds/podcast-1.0.dtd">
<channel>
  <title>Tea &amp; Toast</title>
  <link>http://tea.example/</link>
  <language>en-GB</language>
  <itunes:author>Ada</itunes:author>
  <itunes:owner><itunes:name>Somebody else</itunes:name></itunes:owner>
  <itunes:explicit>false</itunes:explicit>
  <description>Short.</description>
  <itunes:summary><![CDATA[<p>All about <b>tea</b>.</p><p>And toast.</p>]]></itunes:summary>
  <image><url>http://tea.example/small.png</url><title>Not the title</title></image>
  <itunes:image href="https://tea.example/big.png?a=1&amp;b=2"/>
  <item>
    <title>Older</title>
    <guid isPermaLink="false">one</guid>
    <pubDate>Mon, 01 Dec 2025 08:00:00 +0000</pubDate>
    <enclosure url="http://cdn.example/1.mp3?a=1&amp;b=2" length="1" type="audio/mpeg"/>
    <itunes:duration>1:02:03</itunes:duration>
    <itunes:season>2</itunes:season><itunes:episode>7</itunes:episode>
    <itunes:explicit>yes</itunes:explicit>
  </item>
  <item><title>No sound</title><pubDate>Tue, 02 Dec 2025 08:00:00 +0000</pubDate></item>
  <item><title>A film</title><enclosure url="https://cdn.example/f.mp4" type="video/mp4"/></item>
  <item><title>At home</title><enclosure url="http://192.168.1.1/reboot" type="audio/mpeg"/></item>
  <item>
    <title><![CDATA[Newer & <better>]]></title>
    <description>Notes &lt;a href="https://x.example"&gt;here&lt;/a&gt;</description>
    <pubDate>Wed, 03 Dec 2025 08:00:00 GMT</pubDate>
    <enclosure url="https://cdn.example/2.m4a" type="audio/x-m4a"></enclosure>
    <itunes:duration>95</itunes:duration>
  </item>
</channel></rss>"#;

#[test]
fn a_shows_feed_is_read() {
    let air = Air::default().with("https://tea.example/feed", "", FEED);
    let feed = feed::show(&air, " http://tea.example/feed").unwrap();
    assert_eq!(feed.show.feed, "https://tea.example/feed");
    assert_eq!((feed.show.title.as_str(), feed.show.author.as_str()), ("Tea & Toast", "Ada"));
    assert_eq!((feed.show.language.as_str(), feed.show.explicit), ("en-gb", false));
    assert_eq!(feed.show.picture.as_deref(), Some("https://tea.example/big.png?a=1&b=2"));
    assert_eq!(feed.site.as_deref(), Some("https://tea.example/"));
    assert_eq!(feed.about, "All about tea.\n\nAnd toast.");
    let [newer, older] = &feed.episodes[..] else { panic!("{:#?}", feed.episodes) };
    assert_eq!((newer.title.as_str(), newer.about.as_str()), ("Newer & <better>", "Notes here"));
    assert_eq!((newer.id.as_str(), newer.seconds), ("https://cdn.example/2.m4a", Some(95)));
    assert_eq!((older.id.as_str(), older.seconds, older.explicit), ("one", Some(3723), true));
    assert_eq!((older.season, older.number, older.published), (Some(2), Some(7), Some(1_764_576_000)));
    assert_eq!(older.address, "http://cdn.example/1.mp3?a=1&b=2");
}

#[test]
fn a_feed_that_is_broken_gives_what_can_be_read_and_what_is_none_nothing() {
    let cut = &FEED[..FEED.find("<item><title>At home").unwrap()];
    assert_eq!(feed::read(cut, "x").unwrap().episodes.len(), 1);
    // A lone `&`, an end without a beginning, and one too few.
    let odd = "<rss><channel><title>Q & A</title></b><item><title>One<enclosure url='https://a.example/1.mp3'/></item></channel>";
    let read = feed::read(odd, "x").unwrap();
    assert_eq!((read.show.title.as_str(), read.episodes.len()), ("Q & A", 1));
    assert!(feed::read("<html><title>Gone</title></html>", "x").is_none());
    assert!(feed::read("", "x").is_none());
    // Written as Western Europe did.
    let old = b"<?xml version='1.0' encoding='ISO-8859-1'?><rss><channel><title>Caf\xe9</title></channel></rss>";
    let air = Air::default().with("https://a.example/f", "", old);
    assert_eq!(feed::show(&air, "https://a.example/f").unwrap().show.title, "Café");
    // Names a feed makes up for itself are never written out: a few lines could fill memory.
    let bomb =
        "<!DOCTYPE r [<!ENTITY a \"haha\"><!ENTITY b \"&a;&a;\">]><rss><channel><title>T&b;</title></channel></rss>";
    assert!(!feed::read(bomb, "x").unwrap().show.title.contains("haha"));
}

// ---- What is behind an address ----

fn heard(air: Air, address: &str, plain: bool) -> Result<(Codec, Vec<u8>, String)> {
    let air: Arc<dyn Http> = Arc::new(air);
    let mut sound = stream::open(&air, address, 0, plain)?;
    let mut all = Vec::new();
    // (A few bytes at a time, as a decoder may.)
    let mut part = [0; 7];
    loop {
        match sound.body.read(&mut part) {
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Ok(0) | Err(_) => break,
            Ok(some) => all.extend_from_slice(&part[..some]),
        }
    }
    let playing = sound.playing.lock().unwrap().clone();
    Ok((sound.codec, all, playing))
}

#[test]
fn a_station_is_asked_over_https_first_and_over_plain_http_only_once_agreed() {
    let both = || {
        Air::default().with("http://a.example/live", "audio/mpeg", "plain").with(
            "https://a.example/live",
            "audio/mpeg",
            "safe",
        )
    };
    for plain in [false, true] {
        assert_eq!(heard(both(), "http://a.example:80/live", plain).unwrap().1, b"safe");
    }
    let only = || Air::default().with("http://a.example:8000/live", "audio/aacp", "plain");
    match heard(only(), "http://a.example:8000/live", false) {
        Err(Error::PlainHttp { host, .. }) => assert_eq!(host, "a.example:8000"),
        other => panic!("{other:?}"),
    }
    let (codec, sound, _) = heard(only(), "http://a.example:8000/live", true).unwrap();
    assert_eq!((codec, &sound[..]), (Codec::Aac, &b"plain"[..]));
    // Without a connection there is nothing to agree to.
    let away = heard(Air { offline: true, ..only() }, "http://a.example:8000/live", false);
    assert!(matches!(away, Err(Error::Network(_))), "{away:?}");
    // Nothing at home, whoever agreed.
    for home in
        ["http://192.168.1.1/", "http://localhost:631/", "http://[::1]/", "http://router/", "file:///etc/passwd"]
    {
        assert!(heard(Air::default().with(home, "audio/mpeg", "x"), home, true).is_err(), "{home}");
    }
}

#[test]
fn playlists_lead_to_the_sound_and_never_home_or_round_and_round() {
    let air = |list: &str| {
        Air::default()
            .with("https://a.example/l.m3u", "audio/x-mpegurl", list)
            .with("https://a.example/s/live.ogg", "application/octet-stream", "sound")
            .with("http://192.168.1.1/reboot", "audio/mpeg", "home")
    };
    let (codec, sound, _) =
        heard(air("#EXTM3U\n#EXTINF:-1,A\r\n\r\ns/live.ogg\r\n"), "https://a.example/l.m3u", false).unwrap();
    assert_eq!((codec, &sound[..]), (Codec::Ogg, &b"sound"[..]));
    let pls = "[playlist]\nNumberOfEntries=1\nTitle1=x\nFile1=https://a.example/s/live.ogg\n";
    assert_eq!(heard(air(pls), "https://a.example/l.m3u", false).unwrap().1, b"sound");
    assert!(heard(air("http://192.168.1.1/reboot"), "https://a.example/l.m3u", true).is_err());
    assert!(heard(air("l.m3u"), "https://a.example/l.m3u", false).is_err());
    assert!(heard(air("# nothing"), "https://a.example/l.m3u", false).is_err());
}

#[test]
fn what_a_station_is_playing_is_taken_out_of_its_sound() {
    let mut sent = b"0123456789".to_vec();
    let name = b"StreamTitle='It's Ana - Rock 'n' Roll';StreamUrl='';";
    sent.push(name.len().div_ceil(16) as u8);
    sent.extend_from_slice(name);
    sent.resize(11 + name.len().div_ceil(16) * 16, 0);
    sent.extend_from_slice(b"abcdefghij\0klm");
    let air = Air::default().names("https://a.example/", "audio/mpeg", &sent, Some(10));
    let (_, sound, playing) = heard(air, "https://a.example/", false).unwrap();
    assert_eq!(sound, b"0123456789abcdefghijklm");
    assert_eq!(playing, "It's Ana - Rock 'n' Roll");
}

/// One packet of a transport stream, filled up as the format asks.
fn packet(number: u16, begins: bool, body: &[u8]) -> Vec<u8> {
    let mut packet = vec![0x47, u8::from(begins) << 6 | (number >> 8) as u8, number as u8];
    let filler = 184 - body.len();
    packet.push(if filler == 0 { 0x10 } else { 0x30 });
    if filler > 0 {
        packet.push(filler as u8 - 1);
        packet.resize(4 + filler, 0xff);
    }
    packet.extend_from_slice(body);
    packet
}

/// A piece of a stream with AAC in it, after the two tables that say so.
fn transport(sound: &[u8]) -> Vec<u8> {
    let programmes = [&[0, 0, 0xb0, 13, 0, 1, 0xc1, 0, 0, 0, 1, 0xe1, 0][..], &[0; 4]].concat();
    let streams = [
        &[0, 2, 0xb0, 23, 0, 1, 0xc1, 0, 0, 0xe1, 1, 0xf0, 0][..],
        &[0x1b, 0xe1, 2, 0xf0, 0, 0x0f, 0xe1, 1, 0xf0, 0],
        &[0; 4],
    ]
    .concat();
    let headed = [&[0, 0, 1, 0xc0, 0, 0, 0x80, 0x80, 5, 1, 2, 3, 4, 5][..], &sound[..100]].concat();
    [
        packet(0, true, &programmes),
        packet(0x100, true, &streams),
        packet(0x102, true, b"pictures"),
        packet(0x101, true, &headed),
        packet(0x101, false, &sound[100..]),
    ]
    .concat()
}

#[test]
fn the_pieces_of_a_live_stream_are_put_together() {
    let sound: Vec<u8> = (0..220).collect();
    let master = "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=900000,RESOLUTION=640x360\nfilm.m3u8\n\
        #EXT-X-STREAM-INF:BANDWIDTH=48000,CODECS=\"mp4a.40.5\"\nlow.m3u8\n\
        #EXT-X-STREAM-INF:BANDWIDTH=128000,CODECS=\"mp4a.40.2\"\nbest/list.m3u8?t=1\n";
    let list = |first: u32, last: u32, end: &str| {
        let pieces: String = (first..=last).map(|n| format!("#EXTINF:1,\n{n}.ts\n")).collect();
        format!("#EXTM3U\n#EXT-X-TARGETDURATION:1\n#EXT-X-MEDIA-SEQUENCE:{first}\n{pieces}{end}")
    };
    let mut air = Air::default()
        .with("https://a.example/live.m3u8", "application/vnd.apple.mpegurl", master)
        .with("https://a.example/best/list.m3u8?t=1", "", list(10, 14, ""))
        .with("https://a.example/best/list.m3u8?t=1", "", list(12, 15, ""))
        .with("https://a.example/best/list.m3u8?t=1", "", list(13, 16, "#EXT-X-ENDLIST"));
    for n in 12..=16u8 {
        let marked: Vec<u8> = std::iter::once(n).chain(sound[1..].iter().copied()).collect();
        air = air.with(&format!("https://a.example/best/{n}.ts"), "video/mp2t", transport(&marked));
    }
    let (codec, heard, _) = heard(air, "https://a.example/live.m3u8", false).unwrap();
    assert_eq!(codec, Codec::Aac);
    // The last three there are, and each that comes after, once.
    assert_eq!(heard.chunks(220).map(|piece| piece[0]).collect::<Vec<_>>(), [12, 13, 14, 15, 16]);
    assert!(heard.chunks(220).all(|piece| piece[1..] == sound[1..]));
}

/// Its pieces are asked for over https here. Another player would take them as they are
/// written: whoever hands it the list has to know.
#[test]
fn a_list_that_names_pieces_without_encryption_says_so() {
    for (piece, plain_within) in [("1.ts", false), ("http://a.example/1.ts", true)] {
        let list = format!("#EXTM3U\n#EXT-X-TARGETDURATION:1\n#EXTINF:1,\n{piece}\n#EXT-X-ENDLIST\n");
        let air = Air::default().with("https://a.example/l", "application/x-mpegurl", list).with(
            "https://a.example/1.ts",
            "video/mp2t",
            transport(&[7; 220]),
        );
        let http: Arc<dyn Http> = Arc::new(air);
        let sound = stream::open(&http, "https://a.example/l", 0, false).unwrap();
        assert_eq!((sound.address.as_str(), sound.plain_within), ("https://a.example/l", plain_within));
    }
}

#[test]
fn a_live_stream_that_cannot_be_read_says_so() {
    for line in ["#EXT-X-KEY:METHOD=AES-128,URI=\"k\"", "#EXT-X-MAP:URI=\"init.mp4\""] {
        let list = format!("#EXTM3U\n#EXT-X-TARGETDURATION:6\n{line}\n1.ts\n");
        let air = Air::default().with("https://a.example/l", "application/x-mpegurl", list);
        assert!(matches!(heard(air, "https://a.example/l", false), Err(Error::Unsupported(_))), "{line}");
    }
    // Sound by itself in its pieces, with a note in front of each.
    let noted = b"ID3\x04\0\0\0\0\0\x03abc\xff\xf1sound";
    let air = Air::default()
        .with("https://a.example/l", "audio/mpegurl", "#EXTM3U\n#EXT-X-TARGETDURATION:6\n1.aac\n#EXT-X-ENDLIST\n")
        .with("https://a.example/1.aac", "audio/aac", noted);
    let (codec, sound, _) = heard(air, "https://a.example/l", false).unwrap();
    assert_eq!((codec, &sound[..]), (Codec::Aac, &b"\xff\xf1sound"[..]));
}

/// The real connection, to a server in this process.
#[cfg(feature = "net")]
#[test]
fn a_station_is_read_as_it_comes_and_plain_http_on_the_way_is_asked_about() {
    use std::io::BufRead;
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    // One that answers, and not over https.
    let other = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let plain = other.local_addr().unwrap().to_string();
    std::thread::spawn(move || other.incoming().for_each(drop));
    let leads_on = format!("HTTP/1.1 302 Found\r\nLocation: http://{plain}/live\r\n");
    let server = std::thread::spawn(move || {
        let mut asked = Vec::new();
        for answer in [
            "HTTP/1.1 200 OK\r\nContent-Type: Audio/MPEG; x=y\r\nicy-metaint: 16000\r\n\r\nlive".to_string(),
            "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 5-9/10\r\nContent-Length: 5\r\nConnection: close\r\n\r\n56789".into(),
            leads_on + "Content-Length: 0\r\nConnection: close\r\n\r\n",
            "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:1/live\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into(),
        ] {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = std::io::BufReader::new(stream);
            let mut lines = String::new();
            while reader.read_line(&mut lines).unwrap() > 2 {}
            asked.push(lines.to_lowercase());
            reader.get_mut().write_all(answer.as_bytes()).unwrap();
        }
        asked
    });
    let http = crate::http::NetHttp::new(None);
    let address = format!("http://127.0.0.1:{port}/live");
    let mut first = http.listen(&address, &|_| true, 0, true).unwrap();
    assert_eq!((first.content_type.as_str(), first.length, first.names_every), ("audio/mpeg", None, Some(16000)));
    let mut said = [0; 4];
    first.body.read_exact(&mut said).unwrap();
    assert_eq!(&said, b"live");
    let mut part = http.listen(&address, &|_| true, 5, true).unwrap();
    assert_eq!((part.from, part.length), (5, Some(5)));
    let mut rest = String::new();
    part.body.read_to_string(&mut rest).unwrap();
    assert_eq!(rest, "56789");
    let led_on = http.listen(&address, &|_| true, 0, false).map(|heard| heard.landed);
    assert!(matches!(&led_on, Err(Error::PlainHttp { host, .. }) if *host == plain), "{led_on:?}");
    // Where nothing answers at all there is nothing to agree to.
    let nowhere = http.listen(&address, &|_| true, 0, false).map(|heard| heard.landed);
    assert!(matches!(nowhere, Err(Error::Network(_))), "{nowhere:?}");
    let asked = server.join().unwrap();
    assert!(asked[0].contains("icy-metadata: 1") && !asked[0].contains("range:"));
    assert!(asked[1].contains("range: bytes=5-\r\n"));
}

#[test]
fn what_is_kept_is_turned_on_and_off_and_comes_back_the_same() {
    use kept::Kept;
    let station = |id: &str| Station { id: id.into(), name: id.to_uppercase(), ..Station::default() };
    let mut kept = Kept::default();
    assert!(kept.turn_station(&station("a")) && kept.turn_station(&station("b")));
    assert!(kept.has_station("a") && !kept.has_station("c"));
    assert_eq!(kept.stations[0].id, "b");
    assert!(!kept.turn_station(&station("a")) && !kept.has_station("a"));
    let show = Show { feed: "https://a.example/feed".into(), ..Show::default() };
    assert!(kept.turn_show(&show) && kept.follows(&show.feed) && !kept.turn_show(&show) && !kept.follows(&show.feed));
    kept.agree_to_plain("http://a.example/");
    kept.agree_to_plain("http://a.example/");
    assert!(kept.may_be_plain("http://a.example/") && !kept.may_be_plain("http://b.example/"));
    assert_eq!(kept.plain.len(), 1);
    let text = serde_json::to_string(&kept).unwrap();
    assert_eq!(serde_json::from_str::<Kept>(&text).unwrap(), kept);
    // (An older one, that knew less.)
    assert_eq!(serde_json::from_str::<Kept>("{}").unwrap(), Kept::default());
}

/// The smallest PNG there is.
const DOT: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\x06\0\0\0\x1f\x15\xc4\x89\0\0\0\rIDATx\x9cc\xf8\xcf\xc0\xf0\x1f\0\x05\0\x01\xff\x89\x99=\x1d\0\0\0\0IEND\xaeB`\x82";

#[test]
fn a_picture_is_fetched_once_and_never_from_the_persons_own_network() {
    let folder = Folder::new();
    let air = Air::default().with("https://a.example/i.png", "", DOT).with("https://192.168.1.1/i.png", "", DOT);
    let file = fetch_picture(&air, &ask(&folder), "https://a.example/i.png").expect("a picture");
    assert!(file.starts_with(folder.path()) && std::fs::read(&file).unwrap() == DOT);
    assert_eq!(fetch_picture(&air, &ask(&folder), "https://a.example/i.png"), Some(file));
    assert_eq!(fetch_picture(&air, &ask(&folder), "https://192.168.1.1/i.png"), None);
    assert_eq!(air.asked(), ["https://a.example/i.png"]);
}

/// A name on the internet may lead to the router: what counts is where it leads.
#[cfg(feature = "net")]
#[test]
fn a_name_that_leads_home_is_not_asked() {
    let router = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    router.set_nonblocking(true).unwrap();
    let port = router.local_addr().unwrap().port();
    let http = crate::http::NetHttp::with_options(None, "https://api.example", false);
    let address = format!("http://localhost:{port}/reboot");
    assert!(http.listen(&address, &|_| true, 0, true).is_err());
    assert!(!http.is_there(&address));
    assert!(router.accept().is_err(), "it was asked");
}

/// One thing this app cannot read, or does not know, costs none of the others.
#[test]
fn what_a_newer_app_wrote_of_a_thing_stays_with_it() {
    use kept::Kept;
    let folder = Folder::new();
    let file = Kept::file(&folder.path().join("library.json"));
    let written = r#"{"stations":[{"id":"a","tags":null,"name":"A","colour":"red"},{"id":7,"name":"odd"},{"id":"b"}],
        "episodes":[{"at":5.0,"episode":{"id":"e","chapters":[1]},"show":{"feed":"f"}}],"off":["listen:radio"]}"#;
    std::fs::write(&file, written).unwrap();
    let ids = |kept: &Kept| kept.stations.iter().map(|station| station.id.clone()).collect::<Vec<_>>();
    let kept = Kept::read(&file);
    assert_eq!((ids(&kept), kept.is_on(RADIO)), (vec!["a".to_string(), "b".into()], false));
    let (show, episode) = (kept.episodes[0].show.clone(), kept.episodes[0].episode.clone());
    let b = kept.stations[1].clone();
    Kept::change(&file, |kept| {
        kept.turn_station(&b);
        kept.listened(&show, &episode, 9.0, None);
    })
    .unwrap();
    let said: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!((&said["stations"][0]["colour"], said["stations"].as_array().unwrap().len()), (&"red".into(), 2));
    assert_eq!(said["stations"][1], serde_json::json!({"id": 7, "name": "odd"}));
    assert_eq!((&said["episodes"][0]["at"], &said["episodes"][0]["episode"]["chapters"]), (&9.0.into(), &[1].into()));
    // Its place among the others too, and a list of another kind than this one knows.
    let written =
        r#"{"stations":{"by name":[]},"shows":[{"feed":"f"},{"feed":"g","title":8},{"feed":"h"}],"off":[{"until":9}]}"#;
    std::fs::write(&file, written).unwrap();
    Kept::change(&file, |kept| kept.listened(&show, &episode, 9.0, None)).unwrap();
    let said: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(said["stations"], serde_json::json!({"by name": []}));
    assert_eq!((&said["shows"][1]["feed"], &said["shows"][2]["feed"]), (&"g".into(), &"h".into()));
    assert_eq!(said["off"], serde_json::json!([{"until": 9}]));
    // One that is broken is put aside, and whoever finds it is told, also who only looked.
    std::fs::write(&file, "{").unwrap();
    assert!(Kept::read(&file).set_aside.is_some_and(|aside| aside.exists()));
}

#[test]
fn a_feed_with_odd_days_is_still_the_newest_first() {
    let item = |name: &str, day: &str| {
        let sound = format!(r#"<enclosure url="https://c.example/{name}.mp3" type="audio/mpeg"/>"#);
        format!("<item><title>{name}</title><pubDate>{day}</pubDate>{sound}</item>")
    };
    let live = r#"<podcast:liveItem status="ended"><title>Live</title><itunes:image href="https://c.example/l.png"/>
        <enclosure url="https://c.example/live.mp3" type="audio/mpeg"/></podcast:liveItem>"#;
    let text = format!(
        r#"<rss><channel><title>T</title><itunes:image href="https://c.example/t.png"/>{live}{}{}{}{}</channel></rss>"#,
        item("old", "Mon, 01 Dec 2025 15:42 +0000"),
        item("beside", ""),
        item("east", "Tue, 02 Dec 2025 6:00:00 EST"),
        item("new", "Tue, 02 Dec 2025 10:59:00 GMT"),
    );
    let feed = feed::read(&text, "https://c.example/f").unwrap();
    let titles: Vec<_> = feed.episodes.iter().map(|episode| episode.title.as_str()).collect();
    assert_eq!(titles, ["east", "new", "old", "beside"]);
    assert_eq!(feed.episodes[0].published, Some(1_764_673_200));
    // The oldest first, and before them all a word about the show, without a day.
    let text = format!(
        r#"<rss><channel><title>T</title>{}{}{}</channel></rss>"#,
        item("word", ""),
        item("old", "Mon, 01 Dec 2025 15:42:00 +0000"),
        item("new", "Tue, 02 Dec 2025 10:59:00 GMT"),
    );
    let turned = feed::read(&text, "https://c.example/f").unwrap();
    assert_eq!(turned.episodes[0].title, "new");
    assert_eq!(feed.show.picture.as_deref(), Some("https://c.example/t.png"));
}

/// Two megabytes of `&` took minutes: each was looked behind to the end.
#[test]
fn a_feed_of_nothing_but_signs_is_read_in_no_time() {
    let text = format!(
        r#"<rss><channel><title>T</title><description><![CDATA[{}]]></description></channel></rss>"#,
        "&".repeat(2 << 20)
    );
    let begun = std::time::Instant::now();
    assert!(feed::read(&text, "https://c.example/f").unwrap().about.starts_with("&&"));
    assert!(begun.elapsed() < Duration::from_secs(20), "{:?}", begun.elapsed());
}

#[test]
fn a_live_stream_with_no_sound_in_its_pieces_comes_to_an_end() {
    let list = "#EXTM3U\n#EXT-X-TARGETDURATION:1\n#EXT-X-MEDIA-SEQUENCE:1\n1.ts\n2.ts\n";
    let air = Air::default().with("https://a.example/l", "audio/mpegurl", list).with(
        "https://a.example/1.ts",
        "",
        packet(0x102, true, b"pictures"),
    );
    let air = air.with("https://a.example/2.ts", "", packet(0x102, true, b"pictures"));
    assert!(matches!(heard(air, "https://a.example/l", false), Err(Error::Network(_))));
}

#[test]
fn two_apps_keep_things_in_the_same_file() {
    use kept::Kept;
    let folder = Folder::new();
    let file = Kept::file(&folder.path().join("new/library.json"));
    assert!(file.ends_with("new/listening.json"));
    assert!(Kept::file(Path::new("x/demo-library.json")).ends_with("demo-listening.json"));
    assert_eq!(Kept::read(&file), Kept::default());
    let station = |id: &str| Station { id: id.into(), ..Station::default() };
    // One after the other, neither knowing of the other's.
    let one = Kept::change(&file, |kept| _ = kept.turn_station(&station("a"))).unwrap();
    assert!(one.is_on(RADIO));
    let other = Kept::change(&file, |kept| kept.switch(RADIO, false)).unwrap();
    assert!(other.has_station("a") && !other.is_on(RADIO) && other.is_on(PODCASTS));
    assert_eq!(Kept::read(&file), other);
    assert!(Kept::change(&file, |kept| kept.switch(RADIO, true)).unwrap().off.is_empty());
    // A newer app has more in it.
    std::fs::write(&file, r#"{"songs":[1],"stations":[]}"#).unwrap();
    Kept::change(&file, |kept| _ = kept.turn_station(&station("b"))).unwrap();
    assert!(std::fs::read_to_string(&file).unwrap().contains(r#""songs":[1]"#));
    // One that is broken is set aside, and one that cannot be read is let be.
    std::fs::write(&file, "{").unwrap();
    assert!(Kept::change(&file, |kept| _ = kept.turn_station(&station("c"))).unwrap().has_station("c"));
    let kept = |name: &str| {
        std::fs::read_dir(file.parent().unwrap())
            .unwrap()
            .flatten()
            .any(|one| one.file_name().to_string_lossy().contains(name))
    };
    assert!(kept(".corrupt-"));
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir(&file).unwrap();
    assert!(Kept::change(&file, |_| ()).is_err() && file.is_dir());
}

#[test]
fn an_episode_goes_on_where_it_was_left_until_it_was_heard() {
    use kept::Kept;
    let show = |name: &str| Show { feed: format!("https://{name}.example/feed"), ..Show::default() };
    let episode = |id: &str, seconds: u32| Episode {
        id: id.into(),
        about: "Long".into(),
        seconds: Some(seconds),
        ..Episode::default()
    };
    let (one, other) = (show("one"), show("other"));
    let mut kept = Kept::default();
    kept.listened(&one, &episode("1", 3000), 700.0, None);
    // Another show may call its own the same.
    assert_eq!((kept.place(&one.feed, "1"), kept.place(&other.feed, "1")), (700.0, 0.0));
    kept.listened(&one, &episode("2", 3000), 5.0, None);
    kept.listened(&other, &episode("1", 3000), 20.0, Some(2000.0));
    kept.listened(&one, &episode("1", 3000), 710.0, None);
    let next = |kept: &Kept| -> Vec<(String, f64)> {
        let ask = Ask::default();
        kept.to_go_on_with(&ask).map(|begun| (begun.show.feed.clone(), begun.at)).collect()
    };
    // (One that was only tried is not in it.)
    assert_eq!(next(&kept), [(one.feed.clone(), 710.0), (other.feed.clone(), 20.0)]);
    assert!(kept.episodes.iter().all(|begun| begun.episode.about.is_empty()) && kept.episodes.len() == 3);
    // A minute before its end it was heard, and begins anew the next time.
    kept.listened(&one, &episode("1", 3000), 2945.0, None);
    assert!(kept.begun(&one.feed, "1").unwrap().heard && kept.place(&one.feed, "1") == 0.0);
    // Of a short one, a tenth is left.
    kept.listened(&one, &episode("3", 100), 80.0, None);
    assert!(!kept.begun(&one.feed, "3").unwrap().heard);
    kept.listened(&one, &episode("3", 100), 91.0, None);
    assert!(kept.begun(&one.feed, "3").unwrap().heard);
    kept.mark(&other, &episode("1", 3000), true);
    assert!(next(&kept).is_empty());
    for n in 0..600 {
        kept.listened(&one, &episode(&n.to_string(), 3000), 30.0, None);
    }
    assert_eq!((kept.episodes.len(), kept.place(&one.feed, "0"), kept.place(&one.feed, "599")), (500, 0.0, 30.0));
}

#[test]
fn family_mode_does_not_offer_to_go_on_with_what_is_for_adults() {
    let ask = |family_mode| Ask { policy: Policy { family_mode, ..Policy::default() }, ..Ask::default() };
    let station = Station { name: "Porn Radio".into(), ..Station::default() };
    assert!(radio::hidden(&ask(true), &station) && !radio::hidden(&ask(false), &station));
    let mut kept = kept::Kept::default();
    let show = Show { feed: "https://one.example/feed".into(), title: "One".into(), ..Show::default() };
    let episode = |id: &str, explicit| Episode { id: id.into(), explicit, ..Episode::default() };
    kept.listened(&show, &episode("1", true), 30.0, None);
    kept.listened(&show, &episode("2", false), 30.0, None);
    kept.listened(&Show { explicit: true, feed: "x".into(), ..show.clone() }, &episode("3", false), 30.0, None);
    let titled = Episode { title: "Free porn tonight".into(), ..episode("4", false) };
    kept.listened(&show, &titled, 30.0, None);
    let ids =
        |family_mode| kept.to_go_on_with(&ask(family_mode)).map(|begun| begun.episode.id.clone()).collect::<Vec<_>>();
    assert_eq!((ids(false), ids(true)), (["4", "3", "2", "1"].map(String::from).into(), vec!["2".to_string()]));
    // Its show's page and what is on ask the same.
    let hidden = |family_mode, one: &Episode| podcasts::hidden_episode(&ask(family_mode), &show, one);
    assert!(hidden(true, &titled) && hidden(true, &episode("1", true)));
    assert!(!hidden(false, &titled) && !hidden(true, &episode("2", false)));
}
